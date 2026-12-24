import { useAppStore } from '../state/appStore';
import { getBrowserPointcloud } from '../engine/pointcloud/BrowserPointcloudStore';
import { editedTextCloudBytes } from './editedTextCloud';
import { importBrowserPointcloud } from '../engine/pointcloud/importBrowserPointcloud';

export interface DocsSaveActions {
  save(asCopy: boolean): Promise<void>;
  canSave: boolean;
  canSaveAs: boolean;
}

export interface DocsFile {
  id: string;
  name: string;
}

export interface DocsHost {
  initialFileId?: string;
  list(): Promise<DocsFile[]>;
  save?(bytes: Uint8Array, options: { id?: string; name?: string; expectedVersion?: string | number }):
    Promise<DocsFile & { version: string | number }>;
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
  const source = new File([file.bytes], file.name);
  return importBrowserPointcloud(source, {
    docs: { id: file.id, version: file.version, readOnly: file.readOnly, source },
  });
}

export async function saveDocsFile(host: DocsHost, layerId: string, name?: string) {
  const findLayer = () => useAppStore.getState().pointclouds.find(layer => layer.id === layerId);
  const layer = findLayer();
  const docs = layer?.docs;
  if (!host.save || !docs || layer.indexingProgress < 1) throw new Error('Open a file from Docs first.');
  if (name === undefined && (docs.readOnly || !docs.id)) throw new Error('Use Save as to create a copy.');
  const bytes = layer.transformVersion === 0
    ? new Uint8Array(await docs.source.arrayBuffer())
    : await editedTextCloudBytes(docs.source, getBrowserPointcloud(layerId));
  if (findLayer()?.transformVersion !== layer.transformVersion) throw new Error('The scan changed. Save it again.');

  const target = name === undefined ? { id: docs.id, expectedVersion: docs.version } : { name };
  const saved = await host.save(bytes, target);
  useAppStore.setState(state => {
    const current = state.pointclouds.find(item => item.id === layerId);
    if (!current?.docs) return;
    current.docs.id = saved.id;
    current.docs.version = saved.version;
    current.docs.readOnly = false;
    current.fileName = saved.name;
  });
  return saved;
}
