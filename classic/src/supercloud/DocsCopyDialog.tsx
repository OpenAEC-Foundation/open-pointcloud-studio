import { useEffect, useRef, useState } from 'react';

interface Props {
  suggestedName: string;
  extension: string;
  onSave(name: string): void;
  onClose(): void;
}

export function DocsCopyDialog({ suggestedName, extension, onSave, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState(suggestedName);
  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    return () => element.close();
  }, []);
  const valid = name.trim().length > extension.length && name.trim().toLowerCase().endsWith(extension.toLowerCase());
  return (
    <dialog ref={dialog} onCancel={onClose} aria-labelledby="docs-copy-title"
      className="m-auto w-96 rounded border border-cad-border bg-cad-surface p-4 text-cad-text">
      <h2 id="docs-copy-title" className="mb-3 font-semibold">Save a copy in Docs</h2>
      <label>File name ({extension})
        <input autoFocus value={name} onChange={event => setName(event.target.value)}
          onKeyDown={event => {
            if (valid && event.key === 'Enter' && !event.nativeEvent.isComposing) onSave(name.trim());
          }}
          className="mb-3 block w-full rounded border border-cad-border bg-cad-bg p-2" />
      </label>
      <button type="button" className="mr-3 underline" disabled={!valid} onClick={() => onSave(name.trim())}>Save copy</button>
      <button type="button" onClick={onClose}>Cancel</button>
    </dialog>
  );
}
