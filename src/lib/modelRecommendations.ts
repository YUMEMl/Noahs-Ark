import type { HubCatalogItem } from "../types/llm";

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
