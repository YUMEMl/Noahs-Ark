use crate::config::GpuTelemetry;
use tokio::process::Command;

/// GPU のリアルタイム VRAM 使用量・総量・稼働率・温度を取得する
///
/// 1. `nvidia-smi`（NVIDIA GPU: 稼働率・温度まで取得可能）
/// 2. Windows DXGI フォールバック（`dxgi.dll`: AMD Radeon / Intel Arc / 内蔵 GPU / NVIDIA すべてで外部 DLL 不要のネイティブ取得）
pub async fn query_gpu_telemetry() -> Option<GpuTelemetry> {
    if let Some(nv) = query_nvidia_smi_telemetry().await {
        return Some(nv);
    }
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(win_dxgi::query_dxgi_gpu_telemetry)
            .await
            .ok()
            .flatten()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

async fn query_nvidia_smi_telemetry() -> Option<GpuTelemetry> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=name,memory.used,memory.total,utilization.gpu,temperature.gpu",
        "--format=csv,noheader,nounits",
    ]);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = tokio::time::timeout(std::time::Duration::from_secs(2), cmd.output())
        .await
        .ok()?
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_nvidia_smi_csv(&stdout)
}

pub fn parse_nvidia_smi_csv(stdout: &str) -> Option<GpuTelemetry> {
    let line = stdout.lines().find(|l| !l.trim().is_empty())?;
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() < 5 {
        return None;
    }

    let name = parts[0].to_string();
    let vram_used_mb = parts[1].parse::<u64>().ok()?;
    let vram_total_mb = parts[2].parse::<u64>().ok()?;
    let utilization_pct = parts[3].parse::<u32>().unwrap_or(0);
    let temperature_c = parts[4].parse::<u32>().unwrap_or(0);

    Some(GpuTelemetry {
        name,
        vram_used_mb,
        vram_total_mb,
        utilization_pct,
        temperature_c,
    })
}

/// 外部クレート不要の Windows ネイティブ DXGI GPU/VRAM 検出（AMD / Intel / NVIDIA 横断対応）
#[cfg(windows)]
pub(crate) mod win_dxgi {
    use crate::config::GpuTelemetry;
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IDXGIFACTORY1: Guid = Guid {
        data1: 0x770a_ae78,
        data2: 0xf26f,
        data3: 0x4dba,
        data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    };

    const IID_IDXGIADAPTER3: Guid = Guid {
        data1: 0x6459_67a4,
        data2: 0x1392,
        data3: 0x4310,
        data4: [0xa7, 0x98, 0x80, 0x53, 0xce, 0x3e, 0x93, 0xfd],
    };

    const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;
    const DXGI_MEMORY_SEGMENT_GROUP_LOCAL: u32 = 0;

    #[repr(C)]
    struct DxgiAdapterDesc1 {
        description: [u16; 128],
        vendor_id: u32,
        device_id: u32,
        sub_sys_id: u32,
        revision: u32,
        dedicated_video_memory: usize,
        dedicated_system_memory: usize,
        shared_system_memory: usize,
        adapter_luid_low: u32,
        adapter_luid_high: i32,
        flags: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct DxgiQueryVideoMemoryInfo {
        budget: u64,
        current_usage: u64,
        available_for_reservation: u64,
        current_reservation: u64,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
        fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *const c_void;
    }

    type CreateDxgiFactory1Fn =
        unsafe extern "system" fn(riid: *const Guid, pp_factory: *mut *mut c_void) -> i32;
    type QueryInterfaceFn = unsafe extern "system" fn(
        this: *mut c_void,
        riid: *const Guid,
        ppv_object: *mut *mut c_void,
    ) -> i32;
    type ReleaseFn = unsafe extern "system" fn(this: *mut c_void) -> u32;
    type EnumAdapters1Fn = unsafe extern "system" fn(
        this: *mut c_void,
        adapter: u32,
        pp_adapter: *mut *mut c_void,
    ) -> i32;
    type GetDesc1Fn =
        unsafe extern "system" fn(this: *mut c_void, p_desc: *mut DxgiAdapterDesc1) -> i32;
    type QueryVideoMemoryInfoFn = unsafe extern "system" fn(
        this: *mut c_void,
        node_index: u32,
        memory_segment_group: u32,
        p_video_memory_info: *mut DxgiQueryVideoMemoryInfo,
    ) -> i32;

    unsafe fn vtable_fn<T: Copy>(obj: *mut c_void, slot: usize) -> T {
        let vtbl = *(obj as *const *const *const c_void);
        let fn_ptr = *vtbl.add(slot);
        std::mem::transmute_copy::<*const c_void, T>(&fn_ptr)
    }

    unsafe fn com_release(obj: *mut c_void) {
        if !obj.is_null() {
            let release: ReleaseFn = vtable_fn(obj, 2);
            let _ = release(obj);
        }
    }

    fn utf16_nul_to_string(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end]).trim().to_string()
    }

    pub fn query_dxgi_gpu_telemetry() -> Option<GpuTelemetry> {
        let dll_name: Vec<u16> = "dxgi.dll\0".encode_utf16().collect();
        let hmod = unsafe { LoadLibraryW(dll_name.as_ptr()) };
        if hmod.is_null() {
            return None;
        }

        let result = unsafe { query_dxgi_inner(hmod) };
        unsafe {
            FreeLibrary(hmod);
        }
        result
    }

    unsafe fn query_dxgi_inner(hmod: *mut c_void) -> Option<GpuTelemetry> {
        let proc_ptr = GetProcAddress(hmod, c"CreateDXGIFactory1".as_ptr().cast::<u8>());
        if proc_ptr.is_null() {
            return None;
        }
        let create_factory: CreateDxgiFactory1Fn =
            std::mem::transmute::<*const c_void, CreateDxgiFactory1Fn>(proc_ptr);

        let mut factory: *mut c_void = ptr::null_mut();
        let hr = create_factory(&IID_IDXGIFACTORY1, &mut factory);
        if hr < 0 || factory.is_null() {
            return None;
        }

        let enum_adapters1: EnumAdapters1Fn = vtable_fn(factory, 12);
        let mut best: Option<(u64, GpuTelemetry)> = None;

        for idx in 0u32..16u32 {
            let mut adapter: *mut c_void = ptr::null_mut();
            let ehr = enum_adapters1(factory, idx, &mut adapter);
            if ehr < 0 || adapter.is_null() {
                break;
            }

            let mut desc: DxgiAdapterDesc1 = std::mem::zeroed();
            let get_desc1: GetDesc1Fn = vtable_fn(adapter, 10);
            if get_desc1(adapter, &mut desc) >= 0 {
                let is_software = (desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0;
                if !is_software {
                    let name = utf16_nul_to_string(&desc.description);
                    let dedicated_bytes = desc.dedicated_video_memory as u64;
                    let shared_bytes = desc.shared_system_memory as u64;

                    let mut used_bytes = 0u64;
                    let mut budget_bytes = 0u64;
                    let qi: QueryInterfaceFn = vtable_fn(adapter, 0);
                    let mut adapter3: *mut c_void = ptr::null_mut();
                    if qi(adapter, &IID_IDXGIADAPTER3, &mut adapter3) >= 0 && !adapter3.is_null() {
                        let query_mem: QueryVideoMemoryInfoFn = vtable_fn(adapter3, 14);
                        let mut info = DxgiQueryVideoMemoryInfo::default();
                        if query_mem(adapter3, 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) >= 0 {
                            used_bytes = info.current_usage;
                            budget_bytes = info.budget;
                        }
                        com_release(adapter3);
                    }

                    // 専用 VRAM がある外付け GPU を最優先し、iGPU 環境では budget / shared の半分を目安にする
                    let total_bytes = if dedicated_bytes >= 256 * 1024 * 1024 {
                        dedicated_bytes
                    } else if budget_bytes > 0 {
                        budget_bytes
                    } else {
                        shared_bytes / 2
                    };

                    if total_bytes > 0 && !name.is_empty() {
                        let score = if dedicated_bytes >= 256 * 1024 * 1024 {
                            dedicated_bytes.saturating_add(1u64 << 50)
                        } else {
                            total_bytes
                        };
                        let candidate = GpuTelemetry {
                            name,
                            vram_used_mb: used_bytes / (1024 * 1024),
                            vram_total_mb: total_bytes / (1024 * 1024),
                            utilization_pct: 0,
                            temperature_c: 0,
                        };
                        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                            best = Some((score, candidate));
                        }
                    }
                }
            }
            com_release(adapter);
        }

        com_release(factory);
        best.map(|(_, g)| g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi_csv_accurately() {
        let sample = "NVIDIA GeForce RTX 2080 Ti, 9294, 11264, 42, 53\n";
        let gpu = parse_nvidia_smi_csv(sample).unwrap();
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 2080 Ti");
        assert_eq!(gpu.vram_used_mb, 9294);
        assert_eq!(gpu.vram_total_mb, 11264);
        assert_eq!(gpu.utilization_pct, 42);
        assert_eq!(gpu.temperature_c, 53);
    }

    #[test]
    fn returns_none_on_malformed_output() {
        assert!(parse_nvidia_smi_csv("").is_none());
        assert!(parse_nvidia_smi_csv("bad,data").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn dxgi_probe_does_not_crash_and_reads_valid_gpu_if_present() {
        if let Some(gpu) = win_dxgi::query_dxgi_gpu_telemetry() {
            assert!(!gpu.name.is_empty());
            assert!(gpu.vram_total_mb > 0);
        }
    }
}
