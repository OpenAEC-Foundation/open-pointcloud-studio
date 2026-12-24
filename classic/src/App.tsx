import { useEffect, useRef, useState, useCallback } from 'react';
import { PanelRightOpen, PanelRightClose } from 'lucide-react';
import { MenuBar } from './components/layout/MenuBar/MenuBar';
import { Ribbon } from './components/layout/Ribbon/Ribbon';
import { StatusBar } from './components/layout/StatusBar/StatusBar';
import { PointcloudViewer, addBAG3DMeshToScene } from './components/canvas/PointcloudViewer';
import { PointcloudPanel } from './components/panels/PointcloudPanel';
import { BAG3DPanel } from './components/panels/BAG3DPanel';
import { SettingsDialog } from './components/SettingsDialog/SettingsDialog';
import { AppMenu } from './components/dialogs/AppMenu/AppMenu';
import { useAppStore } from './state/appStore';

import { DocsCopyDialog } from './supercloud/DocsCopyDialog';
import { DocsOpenDialog } from './supercloud/DocsOpenDialog';
import { getDocsHost, openDocsFile, saveDocsFile, type DocsHost } from './supercloud/docs';

function App() {
  const rightPanelOpen = useAppStore((s) => s.rightPanelOpen);
  const toggleRightPanel = useAppStore((s) => s.toggleRightPanel);
  const showBAG3DPanel = useAppStore((s) => s.showBAG3DPanel);
  const setShowBAG3DPanel = useAppStore((s) => s.setShowBAG3DPanel);
  const appMenuOpen = useAppStore((s) => s.appMenuOpen);
  const setAppMenuOpen = useAppStore((s) => s.setAppMenuOpen);
  const [showSettings, setShowSettings] = useState(false);

  const [docsHost, setDocsHost] = useState(getDocsHost);
  const [docsPickerOpen, setDocsPickerOpen] = useState(false);
  const [docsError, setDocsError] = useState('');
  const [saveMessage, setSaveMessage] = useState('');
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);
  const [copyTarget, setCopyTarget] = useState<{ id: string; name: string; extension: string } | null>(null);
  const activeDocsLayer = useAppStore(s => s.pointclouds.find(layer => layer.id === s.activePointcloudId && layer.docs));
  const canSaveAs = !!docsHost?.save && !!activeDocsLayer && activeDocsLayer.indexingProgress >= 1 && !saving;
  const canSave = canSaveAs && !!activeDocsLayer?.docs?.id && !activeDocsLayer?.docs?.readOnly;
  const save = useCallback(async (asCopy: boolean, name?: string) => {
    if (!docsHost?.save || !activeDocsLayer?.docs || savingRef.current) return;
    if (asCopy ? !canSaveAs : !canSave) return;
    if (asCopy && name === undefined) {
      const ext = activeDocsLayer.docs.source.name.match(/\.[^.]+$/)?.[0] ?? '';
      const copyName = activeDocsLayer.fileName.replace(/\.[^.]+$/, '') + ' (copy)' + ext;
      setCopyTarget({ id: activeDocsLayer.id, name: copyName, extension: ext });
      return;
    }
    savingRef.current = true;
    setSaving(true);
    setSaveMessage('');
    setDocsError('');
    try {
      const result = await saveDocsFile(docsHost, activeDocsLayer.id, name);
      setSaveMessage(result.id ? `Saved ${result.name} in Docs (version ${result.version}).` : `Downloaded ${result.name}.`);
    } catch (reason) {
      setDocsError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }, [activeDocsLayer, canSave, canSaveAs, docsHost]);
  const saveActions = docsHost?.save ? { save, canSave, canSaveAs } : undefined;
  const initialFile = useRef<{ host: DocsHost; id: string } | null>(null);
  const showDocsPicker = useCallback(() => setDocsPickerOpen(true), []);

  const latestOpen = useRef(0);
  const openFromDocs = useCallback(async (host: DocsHost, id: string) => {
    const request = ++latestOpen.current;
    setDocsError('');
    setSaveMessage('');
    try {
      const layerId = await openDocsFile(host, id);
      if (layerId && latestOpen.current === request) useAppStore.getState().setActivePointcloudId(layerId);
    } catch (reason) {
      setDocsError(reason instanceof Error ? reason.message : String(reason));
    }
  }, []);

  useEffect(() => {
    const connect = () => {
      const host = getDocsHost();
      setDocsHost(host);
      const id = host?.initialFileId;
      if (!host || !id) return;
      if (initialFile.current?.host === host && initialFile.current.id === id) return;
      initialFile.current = { host, id };
      void openFromDocs(host, id);
    };
    window.addEventListener('openaec-host-ready', connect);
    connect();
    return () => window.removeEventListener('openaec-host-ready', connect);
  }, [openFromDocs]);

  const handleBuildingsLoaded = useCallback((geometry: any, buildingCount: number) => {
    addBAG3DMeshToScene(geometry);
    console.log(`Added ${buildingCount} buildings to the scene`);
  }, []);

  // Right panel resizing
  const [rightPanelWidth, setRightPanelWidth] = useState(256);
  const isResizingRight = useRef(false);

  useEffect(() => {
    const handleMouseMove = (e: MouseEvent) => {
      if (!isResizingRight.current) return;
      const newWidth = Math.max(180, Math.min(500, window.innerWidth - e.clientX));
      setRightPanelWidth(newWidth);
    };
    const handleMouseUp = () => {
      if (isResizingRight.current) {
        isResizingRight.current = false;
        document.body.style.cursor = '';
        document.body.style.userSelect = '';
      }
    };
    window.addEventListener('mousemove', handleMouseMove);
    window.addEventListener('mouseup', handleMouseUp);
    return () => {
      window.removeEventListener('mousemove', handleMouseMove);
      window.removeEventListener('mouseup', handleMouseUp);
    };
  }, []);

  // Ctrl+O opens the AppMenu / file open
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (document.querySelector('dialog[open]')) return;
      if (docsHost?.save && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        void save(e.shiftKey);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'o') {
        e.preventDefault();
        if (docsHost) showDocsPicker();
        else setAppMenuOpen(true);
      }
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [docsHost, save, showDocsPicker, setAppMenuOpen]);

  // Block browser shortcuts in production
  useEffect(() => {
    if (import.meta.env.DEV) return;

    const handler = (e: KeyboardEvent) => {
      if (e.key === 'F5' || (e.ctrlKey && e.key === 'r')) e.preventDefault();
      if (e.ctrlKey && e.shiftKey && e.key === 'I') e.preventDefault();
      if (e.ctrlKey && e.key === 'u') e.preventDefault();
      if (e.key === 'F7') e.preventDefault();
    };

    const contextHandler = (e: MouseEvent) => e.preventDefault();

    window.addEventListener('keydown', handler, true);
    window.addEventListener('contextmenu', contextHandler, true);
    return () => {
      window.removeEventListener('keydown', handler, true);
      window.removeEventListener('contextmenu', contextHandler, true);
    };
  }, []);

  return (
    <div className="flex flex-col h-full w-full bg-cad-bg text-cad-text no-select">
      {/* Menu Bar */}
      <MenuBar onSettingsClick={() => setShowSettings(true)} />

      {/* Ribbon */}
      <Ribbon saveActions={saveActions} openDocs={docsHost ? showDocsPicker : undefined} />

      {/* Main Content Area */}
      <div className="flex flex-1 overflow-hidden">
        {/* Center - Pointcloud Viewer */}
        <div className="flex-1 flex flex-col overflow-hidden relative">
          <div className="flex-1 relative overflow-hidden">
            <PointcloudViewer />
          </div>
        </div>

        {/* Right Panel - Pointcloud Properties */}
        {rightPanelOpen ? (
          <div
            className="bg-cad-surface border-l border-cad-border flex flex-col overflow-hidden relative"
            style={{ width: rightPanelWidth, minWidth: 180, maxWidth: 500 }}
          >
            {/* Resize handle */}
            <div
              className="absolute top-0 left-0 w-px h-full cursor-col-resize hover:bg-cad-accent z-10"
              onMouseDown={(e) => {
                e.preventDefault();
                isResizingRight.current = true;
                document.body.style.cursor = 'col-resize';
                document.body.style.userSelect = 'none';
              }}
            />
            {/* Panel header */}
            <div className="flex items-center justify-between px-3 h-7 min-h-[28px] select-none border-b border-cad-border bg-cad-surface">
              <span className="text-xs font-semibold text-cad-text">Pointcloud</span>
              <button
                type="button"
                onClick={toggleRightPanel}
                className="flex items-center justify-center w-5 h-5 rounded hover:bg-cad-hover text-cad-text-dim hover:text-cad-text transition-colors"
                title="Collapse right panel"
              >
                <PanelRightClose size={14} />
              </button>
            </div>
            <div className="flex-1 overflow-y-auto">
              <PointcloudPanel />
            </div>
          </div>
        ) : (
          <div className="flex flex-col bg-cad-surface border-l border-cad-border" style={{ width: 28 }}>
            <button
              type="button"
              onClick={toggleRightPanel}
              className="flex items-center justify-center w-full h-7 hover:bg-cad-hover text-cad-text-dim hover:text-cad-text transition-colors"
              title="Expand right panel"
            >
              <PanelRightOpen size={16} />
            </button>
          </div>
        )}
      </div>

      {/* Bottom Status Bar */}
      <StatusBar />

      {/* App Menu (File backstage overlay) */}
      <AppMenu saveActions={saveActions} openDocs={docsHost ? showDocsPicker : undefined} isOpen={appMenuOpen} onClose={() => setAppMenuOpen(false)} />

      {copyTarget && copyTarget.id === activeDocsLayer?.id && (
        <DocsCopyDialog suggestedName={copyTarget.name} extension={copyTarget.extension}
          onClose={() => setCopyTarget(null)} onSave={name => { setCopyTarget(null); void save(true, name); }} />
      )}
      {docsHost && docsPickerOpen && (
        <DocsOpenDialog host={docsHost} onClose={() => setDocsPickerOpen(false)}
          onChoose={id => { setDocsPickerOpen(false); void openFromDocs(docsHost, id); }} />
      )}
      {docsError && (
        <div role="alert" className="absolute bottom-8 left-4 z-50 rounded border border-cad-border bg-cad-surface p-3">
          Docs: {docsError}
          <button type="button" className="ml-3 underline" onClick={() => setDocsError('')}>Dismiss</button>
        </div>
      )}

      {saveMessage && !docsError && (
        <div role="status" className="absolute bottom-8 left-4 z-50 rounded border border-cad-border bg-cad-surface p-3">
          {saveMessage}
          <button type="button" className="ml-3 underline" onClick={() => setSaveMessage('')}>Dismiss</button>
        </div>
      )}

      {/* Settings Dialog */}
      {showSettings && (
        <SettingsDialog onClose={() => setShowSettings(false)} />
      )}

      {/* BAG3D Panel (modal overlay) */}
      {showBAG3DPanel && (
        <BAG3DPanel
          onClose={() => setShowBAG3DPanel(false)}
          onBuildingsLoaded={handleBuildingsLoaded}
        />
      )}
    </div>
  );
}

export default App;
