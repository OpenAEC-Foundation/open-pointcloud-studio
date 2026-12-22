import { useAppStore } from '../../state/appStore';
import type { PointcloudEntry } from '../../state/slices/pointcloudSlice';
import { setBrowserPointcloud } from './BrowserPointcloudStore';
import { parsePointcloudFile } from './PointcloudParser';

type ImportMetadata = Partial<Pick<PointcloudEntry, 'docs' | 'filePath'>>;

export async function importBrowserPointcloud(file: File, { docs, filePath = file.name }: ImportMetadata = {}) {
  const id = crypto.randomUUID();
  useAppStore.getState().addPointcloud({
    id, fileName: file.name, filePath, format: file.name.slice(file.name.lastIndexOf('.') + 1).toUpperCase(),
    totalPoints: 0, bounds: { minX: 0, minY: 0, minZ: 0, maxX: 0, maxY: 0, maxZ: 0 },
    hasColor: false, hasIntensity: false, hasClassification: false, visible: true,
    indexingProgress: 0, indexingPhase: 'Reading file...', transformVersion: 0, docs,
  });

  try {
    const parsed = await parsePointcloudFile(file, (phase, percent) => {
      useAppStore.getState().updatePointcloudProgress(id, percent / 100, phase);
    });
    if (!useAppStore.getState().pointclouds.some(layer => layer.id === id)) return;
    setBrowserPointcloud(id, parsed);
    const { minX, minY, minZ, maxX, maxY, maxZ } = parsed.header;
    useAppStore.setState(state => {
      const layer = state.pointclouds.find(item => item.id === id);
      if (layer) Object.assign(layer, {
        totalPoints: parsed.positions.length / 3, bounds: { minX, minY, minZ, maxX, maxY, maxZ },
        hasColor: parsed.hasColor, hasIntensity: parsed.hasIntensity,
        hasClassification: parsed.hasClassification, indexingProgress: 1, indexingPhase: 'Ready',
      });
    });
    return id;
  } catch (error) {
    useAppStore.getState().removePointcloud(id);
    throw error;
  }
}
