import { importBrowserPointcloud } from '../../../engine/pointcloud/importBrowserPointcloud';
import { useState, useRef, useCallback } from 'react';
import { useAppStore } from '../../../state/appStore';
import { FILE_INPUT_ACCEPT, SUPPORTED_EXTENSIONS } from '../../../engine/pointcloud/PointcloudParser';
import { setBrowserPointcloud, getBrowserPointcloud } from '../../../engine/pointcloud/BrowserPointcloudStore';
import { reconstructSurface, type ReconstructionProgress } from '../../../engine/pointcloud/SurfaceReconstruction';
import { exportToOBJ, downloadOBJ } from '../../../engine/pointcloud/MeshExporter';
import { exportToPLY, exportToXYZ, exportToPTS, exportToCSV, downloadFile } from '../../../engine/pointcloud/PointcloudExporter';
import { translatePointcloud, scalePointcloud, thinPointcloud } from '../../../engine/pointcloud/PointcloudTransforms';
import { formatPoints } from '../../../utils/format';

export function useRibbonActions(openDocs?: () => void) {
  const activePointcloudId = useAppStore((s) => s.activePointcloudId);
  const incrementTransformVersion = useAppStore((s) => s.incrementTransformVersion);
  const fileInputRef = useRef<HTMLInputElement>(null);

  // Transform inputs
  const [translateX, setTranslateX] = useState(0);
  const [translateY, setTranslateY] = useState(0);
  const [translateZ, setTranslateZ] = useState(0);
  const [scaleX, setScaleX] = useState(1);
  const [scaleY, setScaleY] = useState(1);
  const [scaleZ, setScaleZ] = useState(1);
  const [thinPercent, setThinPercent] = useState(50);

  // Reconstruction state
  const [reconstructing, setReconstructing] = useState(false);
  const [reconOpen, setReconOpen] = useState(false);
  const [reconPhase, setReconPhase] = useState('');
  const [reconPercent, setReconPercent] = useState(0);
  const reconCancelledRef = useRef({ value: false });

  const isTauri = !!(window as any).__TAURI_INTERNALS__;

  const handleTranslate = useCallback(() => {
    if (!activePointcloudId) return;
    translatePointcloud(activePointcloudId, translateX, translateY, translateZ);
    incrementTransformVersion(activePointcloudId);
  }, [activePointcloudId, translateX, translateY, translateZ, incrementTransformVersion]);

  const handleScale = useCallback(() => {
    if (!activePointcloudId) return;
    scalePointcloud(activePointcloudId, scaleX, scaleY, scaleZ);
    incrementTransformVersion(activePointcloudId);
  }, [activePointcloudId, scaleX, scaleY, scaleZ, incrementTransformVersion]);

  const handleThin = useCallback(() => {
    if (!activePointcloudId) return;
    const result = thinPointcloud(activePointcloudId, thinPercent);
    if (result) {
      const newCount = result.positions.length / 3;
      useAppStore.setState((s) => {
        const pc = s.pointclouds.find((p) => p.id === activePointcloudId);
        if (pc) pc.totalPoints = newCount;
      });
      incrementTransformVersion(activePointcloudId);
    }
  }, [activePointcloudId, thinPercent, incrementTransformVersion]);

  const handleReconstruct = useCallback(async () => {
    if (!activePointcloudId || reconstructing) return;
    const parsed = getBrowserPointcloud(activePointcloudId);
    if (!parsed) {
      alert('No pointcloud data found. Load a pointcloud first.');
      return;
    }

    reconCancelledRef.current = { value: false };
    setReconstructing(true);
    setReconOpen(true);
    setReconPhase('Initializing');
    setReconPercent(0);

    try {
      const result = await reconstructSurface(parsed.positions, {
        kNeighbors: 15,
        onProgress: (progress: ReconstructionProgress) => {
          setReconPhase(progress.phase);
          setReconPercent(progress.percent);
        },
        cancelled: reconCancelledRef.current,
      });

      parsed.indices = result.indices;
      setBrowserPointcloud(activePointcloudId, parsed);
      incrementTransformVersion(activePointcloudId);

      setReconPhase(`Complete — ${result.indices.length / 3} triangles`);
      setReconPercent(100);
      await new Promise((r) => setTimeout(r, 1200));
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (msg !== 'Reconstruction cancelled') {
        alert(`Reconstruction failed:\n${msg}`);
      }
    } finally {
      setReconstructing(false);
      setReconOpen(false);
    }
  }, [activePointcloudId, reconstructing, incrementTransformVersion]);

  const handleReconCancel = useCallback(() => {
    reconCancelledRef.current.value = true;
    setReconPhase('Cancelling...');
  }, []);

  const handleExportOBJ = useCallback(() => {
    if (!activePointcloudId) return;
    const parsed = getBrowserPointcloud(activePointcloudId);
    if (!parsed) {
      alert('No pointcloud data found.');
      return;
    }
    if (!parsed.indices || parsed.indices.length === 0) {
      alert('No mesh data. Run "Reconstruct" first to generate a mesh.');
      return;
    }

    const pc = useAppStore.getState().pointclouds.find((p) => p.id === activePointcloudId);
    const baseName = pc?.fileName?.replace(/\.[^.]+$/, '') ?? 'mesh';

    const obj = exportToOBJ(parsed.positions, parsed.indices, undefined, parsed.colors);
    downloadOBJ(obj, `${baseName}.obj`);
  }, [activePointcloudId]);

  const handleExport = useCallback((format: 'ply-binary' | 'ply-ascii' | 'obj' | 'xyz' | 'pts' | 'csv') => {
    if (!activePointcloudId) return;
    const parsed = getBrowserPointcloud(activePointcloudId);
    if (!parsed) {
      alert('No pointcloud data found. Load a pointcloud first.');
      return;
    }

    const pc = useAppStore.getState().pointclouds.find((p) => p.id === activePointcloudId);
    const baseName = pc?.fileName?.replace(/\.[^.]+$/, '') ?? 'pointcloud';

    switch (format) {
      case 'ply-binary': {
        const blob = exportToPLY(parsed, true);
        downloadFile(blob, `${baseName}.ply`);
        break;
      }
      case 'ply-ascii': {
        const blob = exportToPLY(parsed, false);
        downloadFile(blob, `${baseName}.ply`);
        break;
      }
      case 'obj': {
        if (!parsed.indices || parsed.indices.length === 0) {
          alert('No mesh data. Run "Reconstruct" first to export OBJ.');
          return;
        }
        const obj = exportToOBJ(parsed.positions, parsed.indices, undefined, parsed.colors);
        downloadOBJ(obj, `${baseName}.obj`);
        break;
      }
      case 'xyz': {
        const content = exportToXYZ(parsed);
        downloadFile(content, `${baseName}.xyz`);
        break;
      }
      case 'pts': {
        const content = exportToPTS(parsed);
        downloadFile(content, `${baseName}.pts`);
        break;
      }
      case 'csv': {
        const content = exportToCSV(parsed);
        downloadFile(content, `${baseName}.csv`);
        break;
      }
    }
  }, [activePointcloudId]);

  const handleImport = useCallback(async () => {
    if (isTauri) {
      try {
        const { open } = await import('@tauri-apps/plugin-dialog');
        const result = await open({
          multiple: true,
          filters: [{ name: 'Point Clouds', extensions: SUPPORTED_EXTENSIONS.map(e => e.slice(1)) }],
        });
        if (!result) return;

        const files = Array.isArray(result) ? result : [result];

        for (const filePath of files) {
          const fileName = filePath.split(/[/\\]/).pop() || 'unknown';
          const ext = fileName.substring(fileName.lastIndexOf('.')).toLowerCase();
          const isNativeLAS = ext === '.las' || ext === '.laz';

          if (isNativeLAS) {
            // LAS/LAZ: use Rust backend parser + octree
            const { invoke } = await import('@tauri-apps/api/core');

            try {
              const meta: any = await invoke('pointcloud_open', { filePath });
              const rustId = meta.id;

              useAppStore.getState().addPointcloud({
                id: rustId,
                fileName,
                filePath,
                format: meta.format,
                totalPoints: meta.total_points,
                bounds: {
                  minX: meta.bounds.min_x,
                  minY: meta.bounds.min_y,
                  minZ: meta.bounds.min_z,
                  maxX: meta.bounds.max_x,
                  maxY: meta.bounds.max_y,
                  maxZ: meta.bounds.max_z,
                },
                hasColor: meta.has_color,
                hasIntensity: meta.has_intensity,
                hasClassification: meta.has_classification,
                visible: true,
                indexingProgress: 0,
                indexingPhase: 'Reading points...',
                transformVersion: 0,
              });

              // Poll Rust backend until octree is fully built
              const pollProgress = async () => {
                while (true) {
                  await new Promise((r) => setTimeout(r, 500));
                  try {
                    const prog: any = await invoke('pointcloud_get_progress', { id: rustId });
                    useAppStore.getState().updatePointcloudProgress(
                      rustId,
                      prog.progress,
                      prog.phase,
                    );
                    if (prog.progress >= 1.0 || prog.phase === 'Complete') {
                      useAppStore.getState().updatePointcloudProgress(rustId, 1.0, 'Ready');
                      break;
                    }
                    if (prog.phase.startsWith('Error:')) {
                      console.error('Octree build failed:', prog.phase);
                      break;
                    }
                  } catch {
                    break;
                  }
                }
              };
              pollProgress();
            } catch (err) {
              console.error('Failed to open pointcloud:', err);
            }
          } else {
            // Non-LAS formats: read file bytes, use frontend parser
            try {
              const { readFile } = await import('@tauri-apps/plugin-fs');
              const bytes = await readFile(filePath);
              const file = new File([bytes], fileName);

              await importBrowserPointcloud(file, { filePath });
            } catch (err) {
              console.error('Failed to parse pointcloud file:', err);
            }
          }
        }
      } catch (err) {
        console.error('Import failed:', err);
      }
    } else {
      if (openDocs) openDocs();
      else fileInputRef.current?.click();
    }
  }, [isTauri, openDocs]);

  const handleFileInputChange = useCallback(async (e: React.ChangeEvent<HTMLInputElement>) => {
    const input = e.currentTarget;
    const files = Array.from(input.files ?? []);
    input.value = '';
    for (const file of files) {
      try {
        await importBrowserPointcloud(file);
      } catch (error) {
        alert(`Failed to parse ${file.name}:\n${error instanceof Error ? error.message : String(error)}`);
      }
    }
  }, []);

  return {
    // File input
    fileInputRef,
    FILE_INPUT_ACCEPT,
    handleImport,
    handleFileInputChange,
    handleExport,
    handleExportOBJ,
    // Transforms
    translateX, setTranslateX,
    translateY, setTranslateY,
    translateZ, setTranslateZ,
    scaleX, setScaleX,
    scaleY, setScaleY,
    scaleZ, setScaleZ,
    thinPercent, setThinPercent,
    handleTranslate,
    handleScale,
    handleThin,
    // Reconstruction
    reconstructing,
    reconOpen,
    reconPhase,
    reconPercent,
    handleReconstruct,
    handleReconCancel,
    // Utils
    formatBudget: formatPoints,
  };
}
