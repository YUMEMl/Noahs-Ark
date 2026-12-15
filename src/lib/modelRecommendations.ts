import type { HubCatalogItem, RuntimeBackend } from "../types/llm";

/** Picks the highest fidelity main model whose catalog VRAM guidance fits the GPU. */
export function recommendMainModelId(
  catalog: HubCatalogItem[],
  gpuVramGb?: number,
): string | null {
  if (gpuVramGb == null || !Number.isFinite(gpuVramGb) || gpuVramGb <= 0) {
    return null;
  }

  let best: HubCatalogItem | null = null;
  for (const item of catalog) {
    if (item.role !== "main" || gpuVramGb < item.minVramGb) continue;
    if (
      best === null ||
      item.minVramGb > best.minVramGb ||
      (item.minVramGb === best.minVramGb && item.sizeGb > best.sizeGb)
    ) {
      best = item;
    }
  }
  return best?.id ?? null;
}

/**
 * Recommends the safest llama.cpp runtime backend for the detected GPU.
 * Prevents AMD Radeon / Intel GPUs (reported via Win32 DXGI) from defaulting to NVIDIA-only CUDA.
 */
export function recommendRuntimeBackend(
  gpuName?: string | null,
  gpuVramGb?: number,
): RuntimeBackend {
  const name = (gpuName ?? "").trim();
  if (/nvidia|geforce|\brtx\b|\bgtx\b|quadro|tesla/i.test(name)) {
    return "cuda";
  }
  if (
    /microsoft basic|llvmpipe|swiftshader|basic render/i.test(name) ||
    (gpuVramGb != null && Number.isFinite(gpuVramGb) && gpuVramGb <= 0)
  ) {
    return "cpu";
  }
  return "vulkan";
}
