import { importBrowserPointcloud } from '../engine/pointcloud/importBrowserPointcloud';

export interface DocsFile {
  id: string;
  name: string;
}

export interface DocsHost {
  initialFileId?: string;
  list(): Promise<DocsFile[]>;
  open(id: string): Promise<DocsFile & {
    bytes: ArrayBuffer | Uint8Array<ArrayBuffer>;
    version: string | number;
    readOnly: boolean;
  }>;
}

declare global {
  interface Window { openaecHost?: DocsHost }
}

export function getDocsHost() {
  return '__TAURI_INTERNALS__' in window ? undefined : window.openaecHost;
}

export async function openDocsFile(host: DocsHost, id: string) {
  const file = await host.open(id);
  await importBrowserPointcloud(new File([file.bytes], file.name), {
    docs: { id: file.id, version: file.version, readOnly: file.readOnly },
  });
}
