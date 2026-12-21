import { useEffect, useRef, useState } from 'react';
import type { DocsFile, DocsHost } from './docs';

interface Props {
  host: DocsHost;
  onChoose: (id: string) => void;
  onClose: () => void;
}

export function DocsOpenDialog({ host, onChoose, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [files, setFiles] = useState<DocsFile[]>();
  const [error, setError] = useState('');

  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    return () => element.close();
  }, []);

  useEffect(() => {
    let current = true;
    async function listFiles() {
      try {
        const entries = await host.list();
        if (current) setFiles(entries);
      } catch (reason) {
        if (current) setError(reason instanceof Error ? reason.message : String(reason));
      }
    }
    void listFiles();
    return () => { current = false; };
  }, [host]);

  return (
    <dialog ref={dialog} aria-labelledby="docs-open-title" onCancel={onClose}
      className="m-auto w-96 max-h-[75vh] overflow-y-auto rounded border border-cad-border bg-cad-surface p-4 text-cad-text">
      <h2 id="docs-open-title" className="mb-3 font-semibold">Open from Docs</h2>
      {error ? <p role="alert">Could not list files: {error}</p>
        : !files ? <p role="status">Loading files…</p>
        : files.length === 0 ? <p>No files in this Docs folder.</p>
        : files.map(file => (
          <button type="button" className="block w-full rounded p-2 text-left hover:bg-cad-hover"
            key={file.id} onClick={() => onChoose(file.id)}>{file.name}</button>
        ))}
      <button type="button" className="mt-4 rounded border border-cad-border px-3 py-1" onClick={onClose}>Cancel</button>
    </dialog>
  );
}
