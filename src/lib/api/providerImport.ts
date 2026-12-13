import { invoke } from "@tauri-apps/api/core";

export interface ProviderImportItem {
  reference: string;
  fingerprint: string;
  name: string;
  from?: string;
  host: string;
  modelCount: number;
  missingCatalogModels?: number;
  status: "new" | "same" | "vendor" | "taken";
  existing?: string | null;
  skip?: string | null;
  enabled: boolean;
  subscription?: boolean;
}
export interface ProviderImportSource {
  id: string;
  name: string;
  path: string;
  found: boolean;
  error?: string | null;
  detectedCount?: number;
  excludedGatewayCount?: number;
  items: ProviderImportItem[];
}
export interface ProviderImportPick {
  source: string;
  reference: string;
  fingerprint: string;
  mode: "add" | "key";
  name?: string;
}
export interface FilteredImportModels {
  provider: string;
  models: string[];
}
export interface ProviderImportResult {
  added: number;
  skipped: number;
  filteredModels?: FilteredImportModels[];
}
export const providerImportApi = {
  preview: (sourcePath?: string, ccSwitchPath?: string) =>
    invoke<ProviderImportSource[]>("preview_provider_import", {
      magpiePath: sourcePath,
      ccSwitchPath,
    }),
  import: (
    picks: ProviderImportPick[],
    sourcePath?: string,
    ccSwitchPath?: string,
  ) =>
    invoke<ProviderImportResult>("import_provider_sources", {
      picks,
      magpiePath: sourcePath,
      ccSwitchPath,
    }),
};
