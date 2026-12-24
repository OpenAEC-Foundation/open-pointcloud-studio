/**
 * The `pointcloud_*` tools for the assistant of OpenAEC SuperCloud (browser build only, `window.__OPDS_APP__`).
 *
 * The site sends a tool call through its bridge to `run(name, args)` in the frame of the app. The tools read the loaded
 * clouds and set the view through `PointcloudHost` (pointcloudHost.ts: the store and the viewer); they change no point
 * data, so there is nothing to undo. No network, no popups, no messages to other windows. A refusal is an Error with a
 * short code; a value is plain JSON.
 *
 * Coordinates for the assistant are those of the file of the active cloud (X east, Y north, Z up). The scene holds
 * every cloud relative to its own centre with Y up: scene = (X - cx, Z - cz, -(Y - cy)).
 */
import { insideClip, worldCoordinates } from '../engine/pointcloud/coordinates.ts';
import toolCatalogue from './mcp-tools.json' with { type: 'json' };
import type { PointcloudClipBox, PointcloudColorMode, PointcloudEntry } from '../state/slices/pointcloudSlice.ts';

export type Vec3 = [number, number, number];
export interface CloudData {
  positions: Float32Array;
  intensities: Float32Array;
  classifications: Float32Array;
  center: Vec3;
}
export interface PointcloudHost {
  state(): {
    pointclouds: PointcloudEntry[];
    activePointcloudId: string | null;
    pointcloudColorMode: PointcloudColorMode;
    pointcloudPointSize: number;
    edlEnabled: boolean;
    clipBox: PointcloudClipBox | null;
    visibleClassifications: number[];
  };
  data(id: string): CloudData | undefined;
  setColorMode(mode: PointcloudColorMode): void;
  setPointSize(size: number): void;
  setVisibleClassifications(codes: number[]): void;
  setVisible(id: string, visible: boolean): void;
  setActive(id: string): void;
  clearSelection(): void;
  setClipBox(box: PointcloudClipBox | null): void;
  /** Camera in scene coordinates; null without a viewer. */
  camera(): { position: Vec3; target: Vec3; fov: number } | null;
  setCamera(position: Vec3, target: Vec3): boolean;
  /** The view as an image (PNG or JPEG data URL), longest side at most `max` px; null without WebGL. */
  capture(max: number, type: 'image/png' | 'image/jpeg'): string | null;
}
export interface SiteAppToolDefinition { name: string; description: string; inputSchema: Schema }
export interface SiteAppTools {
  tools(): string[];
  definitions(): Promise<SiteAppToolDefinition[]>;
  run(name: string, args?: Record<string, unknown>): Promise<unknown>;
}

// --- Argument schemas (a small subset of JSON Schema, checked here) -----------------------------------------------

type Schema =
  | { type: 'object'; properties: Record<string, Schema>; required?: string[]; additionalProperties: false; description?: string }
  | { type: 'number' | 'integer'; minimum?: number; maximum?: number; description?: string }
  | { type: 'string'; enum?: string[]; maxLength?: number; description?: string }
  | { type: 'boolean'; description?: string };

function check(value: unknown, schema: Schema, path: string): void {
  const fail = (reason: string) => { throw new Error(`ongeldige_argumenten: ${path || 'argumenten'} ${reason}`); };
  if (schema.type === 'object') {
    if (typeof value !== 'object' || value === null || Array.isArray(value)) fail('moet een object zijn');
    const record = value as Record<string, unknown>;
    const fields = Object.entries(record);
    for (const [key] of fields) {
      if (!Object.prototype.hasOwnProperty.call(schema.properties, key)) {
        const accepted = Object.keys(schema.properties).sort();
        const hint = accepted.length ? `Toegestane velden: ${accepted.join(', ')}.` : 'Deze opdracht heeft geen parameters.';
        fail(`kent ${key} niet. ${hint}`);
      }
    }
    for (const key of schema.required ?? []) if (record[key] === undefined) fail(`mist ${key}`);
    for (const [key, item] of fields) {
      if (item !== undefined) check(item, schema.properties[key], path ? `${path}.${key}` : key);
    }
  } else if (schema.type === 'number' || schema.type === 'integer') {
    if (typeof value !== 'number' || !Number.isFinite(value)) fail('moet een getal zijn');
    const n = value as number;
    if (schema.type === 'integer' && !Number.isInteger(n)) fail('moet een geheel getal zijn');
    if (schema.minimum !== undefined && n < schema.minimum) fail(`moet minstens ${schema.minimum} zijn`);
    if (schema.maximum !== undefined && n > schema.maximum) fail(`mag hoogstens ${schema.maximum} zijn`);
  } else if (schema.type === 'string') {
    if (typeof value !== 'string') fail('moet tekst zijn');
    if (schema.enum && !schema.enum.includes(value as string)) fail(`moet een van ${schema.enum.join(', ')} zijn`);
    if (schema.maxLength !== undefined && (value as string).length > schema.maxLength) fail('is te lang');
  } else if (typeof value !== 'boolean') fail('moet true of false zijn');
}

// World-space yaw and elevation used by the desktop CameraPreset actions.
const presetAngles: Record<string, [number, number]> = {
  top: [-Math.PI / 2, Math.PI / 2], bottom: [-Math.PI / 2, -Math.PI / 2],
  front: [-Math.PI / 2, 0], back: [Math.PI / 2, 0], left: [Math.PI, 0], right: [0, 0],
  isometric: [-0.8, 0.6],
};
const modes: Record<string, PointcloudColorMode> = { rgb: 'rgb', intensiteit: 'intensity', hoogte: 'elevation', classificatie: 'classification' };
const modeNames: Record<PointcloudColorMode, string> = { rgb: 'rgb', intensity: 'intensiteit', elevation: 'hoogte', classification: 'classificatie' };
const definitions = toolCatalogue as SiteAppToolDefinition[];

// --- Geometry -------------------------------------------------------------------------------------------------------

type World = { x: number; y: number; z: number };
const round = (value: number, digits = 3) => { const f = 10 ** digits; return Math.round(value * f) / f; };
const toWorld = (scene: Vec3, center: Vec3): World => {
  const { x, y, z } = worldCoordinates(scene, center);
  return { x: round(x), y: round(y), z: round(z) };
};
const toScene = ({ x, y, z }: World, [cx, cy, cz]: Vec3): Vec3 => [x - cx, z - cz, -(y - cy)];
/** Large enough for "the whole cloud" along an axis, small enough for float32 in the shader. */
const FAR = 1e7;
/** A data URL bigger than this costs the model too much; the capture gets smaller until it fits. */
const MAX_CAPTURE_CHARS = 1_000_000;

/** Bounds of the points of one cloud in world coordinates, cached per positions array. */
const boundsCache = new WeakMap<Float32Array, { version: number; min: World; max: World }>();
function cloudBounds(data: CloudData, version: number) {
  const cached = boundsCache.get(data.positions);
  if (cached && cached.version === version) return { min: cached.min, max: cached.max };
  const p = data.positions, lo: Vec3 = [Infinity, Infinity, Infinity], hi: Vec3 = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < p.length; i += 3) for (let k = 0; k < 3; k++) { const v = p[i + k]; if (v < lo[k]) lo[k] = v; if (v > hi[k]) hi[k] = v; }
  if (p.length === 0) return null;
  // Scene z is -Y: its minimum is the maximum Y.
  const a = worldCoordinates(lo, data.center), b = worldCoordinates(hi, data.center);
  const result = { min: { x: a.x, y: b.y, z: a.z }, max: { x: b.x, y: a.y, z: b.z } };
  boundsCache.set(data.positions, { version, ...result });
  return result;
}

// Point removal replaces the attributes array. Camera and visibility changes can reuse the result.
const classesCache = new WeakMap<Float32Array, number[]>();
function sampledClassCodes(classes: Float32Array): number[] {
  const cached = classesCache.get(classes);
  if (cached) return cached;
  const found = new Set<number>();
  for (const code of classes) {
    if (Number.isInteger(code) && code >= 0 && code <= 255) found.add(code);
  }
  const codes = [...found].sort((a, b) => a - b);
  classesCache.set(classes, codes);
  return codes;
}

function supportsColorMode(layers: PointcloudEntry[], mode: PointcloudColorMode): boolean {
  if (layers.length === 0 || mode === 'elevation') return true;
  const attribute = { rgb: 'hasColor', intensity: 'hasIntensity', classification: 'hasClassification' } as const;
  return layers.some(layer => layer[attribute[mode]]);
}

export function createSiteAppTools(host: PointcloudHost): SiteAppTools {
  const ready = () => host.state().pointclouds.filter(pc => pc.indexingProgress >= 1 && host.data(pc.id));
  const find = (key: string | undefined) => {
    const state = host.state(), list = ready();
    if (key === undefined) {
      const found = list.find(pc => pc.id === state.activePointcloudId) ?? list[0];
      if (!found) throw new Error('geen_wolk: open eerst een puntenwolk');
      return found;
    }
    const found = list.find(pc => pc.id === key) ?? list.find(pc => pc.fileName === key);
    if (!found) throw new Error(`onbekende_wolk: ${key}`);
    return found;
  };
  /** The reference for coordinates: the centre of the active cloud. */
  const reference = () => host.data(find(undefined).id)!.center;
  const visible = () => ready().filter(pc => pc.visible).map(pc => ({ entry: pc, data: host.data(pc.id)! }));
  /** Scene-space box around everything visible. */
  const sceneBox = () => {
    const lo: Vec3 = [Infinity, Infinity, Infinity], hi: Vec3 = [-Infinity, -Infinity, -Infinity];
    for (const { entry, data } of visible()) {
      const b = cloudBounds(data, entry.transformVersion);
      if (!b) continue;
      const s1 = toScene(b.min, data.center), s2 = toScene(b.max, data.center);
      for (let k = 0; k < 3; k++) { lo[k] = Math.min(lo[k], s1[k], s2[k]); hi[k] = Math.max(hi[k], s1[k], s2[k]); }
    }
    if (!Number.isFinite(lo[0])) throw new Error('geen_wolk: er is geen zichtbare puntenwolk');
    return { lo, hi };
  };

  const stand = () => {
    const state = host.state(), list = ready(), camera = host.camera();
    const center = list.length ? reference() : null;
    const classes = new Set<number>();
    for (const entry of list) {
      if (!entry.hasClassification) continue;
      for (const code of sampledClassCodes(host.data(entry.id)!.classifications)) classes.add(code);
    }
    return {
      hidden_classes: Array.from({ length: 256 }, (_, code) => code).filter(code => !state.visibleClassifications.includes(code)),
      sampled_classes: [...classes].sort((a, b) => a - b),
      wolken: state.pointclouds.map((pc, index) => {
        const data = host.data(pc.id), bounds = data && pc.indexingProgress >= 1 ? cloudBounds(data, pc.transformVersion) : null;
        return {
          index, id: pc.id, bestand: pc.fileName, formaat: pc.format, punten: pc.totalPoints, zichtbaar: pc.visible, actief: pc.id === state.activePointcloudId,
          ...(pc.indexingProgress < 1 ? { laden: { voortgang: round(pc.indexingProgress, 2), fase: pc.indexingPhase } } : {}),
          ...(bounds ? { begrenzing: bounds } : {}),
          attributen: { rgb: pc.hasColor, intensiteit: pc.hasIntensity, classificatie: pc.hasClassification },
        };
      }),
      kleurmodus: modeNames[state.pointcloudColorMode], puntgrootte: state.pointcloudPointSize, edl: state.edlEnabled,
      camera: camera && center ? { positie: toWorld(camera.position, center), doel: toWorld(camera.target, center) } : null,
      doorsnede: state.clipBox && center ? clipInWorld(state.clipBox, center) : null,
    };
  };
  const clipInWorld = (box: PointcloudClipBox, center: Vec3) => {
    const a = worldCoordinates(box.min, center), b = worldCoordinates(box.max, center);
    const clamp = (v: number) => Math.abs(v) > FAR / 2 ? null : v;
    return { min: { x: clamp(a.x), y: clamp(b.y), z: clamp(a.z) }, max: { x: clamp(b.x), y: clamp(a.y), z: clamp(b.z) } };
  };

  const camera = (args: { preset?: string; aanzicht?: string; positie?: World; doel?: World }) => {
    const current = host.camera();
    if (!current) throw new Error('geen_beeld: de 3D-weergave is er niet');
    if (args.preset) {
      if (args.aanzicht || args.positie || args.doel) throw new Error('ongeldige_argumenten: gebruik preset als enige argument');
      const [x, y, z] = current.target;
      const distance = Math.hypot(current.position[0] - x, current.position[1] - y, current.position[2] - z);
      if (!distance) throw new Error('ongeldige_camera: camerapositie en draaipunt vallen samen');
      const [yaw, elevation] = presetAngles[args.preset];
      // OrbitControls needs a horizontal direction even at a pole to keep the roll stable.
      const pitch = Math.max(-Math.PI / 2 + 1e-6, Math.min(Math.PI / 2 - 1e-6, elevation));
      const horizontal = distance * Math.cos(pitch);
      host.setCamera([x + horizontal * Math.cos(yaw), y + distance * Math.sin(pitch), z - horizontal * Math.sin(yaw)], current.target);
      return { ok: true, view: args.preset.toUpperCase() };
    }
    const center = reference();
    if (args.positie || args.doel) {
      if (!args.positie || !args.doel) throw new Error('ongeldige_argumenten: positie en doel horen samen');
      if (args.aanzicht) throw new Error('ongeldige_argumenten: kies aanzicht of positie en doel');
      host.setCamera(toScene(args.positie, center), toScene(args.doel, center));
    } else {
      const { lo, hi } = sceneBox(), target: Vec3 = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2];
      const radius = Math.max(Math.hypot(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]) / 2, 0.5), d = radius * 2.5, e = d * 1e-3;
      const offsets: Record<string, Vec3> = {
        passend: [d * 0.5, d * 0.7, d * 0.5], iso: [d * 0.6, d * 0.6, d * 0.6],
        boven: [0, d, e], onder: [0, -d, e], voor: [0, 0, d], achter: [0, 0, -d], links: [-d, 0, 0], rechts: [d, 0, 0],
      };
      const offset = offsets[args.aanzicht ?? 'passend'];
      host.setCamera([target[0] + offset[0], target[1] + offset[1], target[2] + offset[2]], target);
    }
    const now = host.camera()!;
    return { positie: toWorld(now.position, center), doel: toWorld(now.target, center) };
  };

  /** Nearest point of the visible clouds to a world point. */
  const nearest = (at: World) => {
    let best: { world: World; distance: number } | null = null;
    const layers = visible();
    if (!layers.length) throw new Error('geen_wolk: er is geen zichtbare puntenwolk');
    const box = host.state().clipBox;
    const classes = new Set(host.state().visibleClassifications);
    for (const { entry, data } of layers) {
      const [px, py, pz] = toScene(at, data.center), p = data.positions;
      let bestIndex = -1, bestSquare = Infinity;
      for (let i = 0; i < p.length; i += 3) {
        if (entry.hasClassification && !classes.has(data.classifications[i / 3])) continue;
        if (box && !insideClip(box, p[i], p[i + 1], p[i + 2])) continue;
        const dx = p[i] - px, dy = p[i + 1] - py, dz = p[i + 2] - pz, square = dx * dx + dy * dy + dz * dz;
        if (square < bestSquare) { bestSquare = square; bestIndex = i; }
      }
      if (bestIndex >= 0 && (!best || Math.sqrt(bestSquare) < best.distance)) {
        const scene: Vec3 = [p[bestIndex], p[bestIndex + 1], p[bestIndex + 2]];
        best = { world: toWorld(scene, data.center), distance: Math.sqrt(bestSquare) };
      }
    }
    if (!best) throw new Error('geen_punten: geen zichtbare punten om op vast te klikken');
    return best;
  };

  const measure = (args: { van: World; naar: World; vastklikken?: boolean }) => {
    let from = args.van, to = args.naar;
    const snapped: Record<string, unknown> = {};
    if (args.vastklikken) {
      const a = nearest(from), b = nearest(to);
      from = a.world; to = b.world;
      snapped.vastgeklikt = { van: round(a.distance), naar: round(b.distance) };
    }
    const dx = to.x - from.x, dy = to.y - from.y, dz = to.z - from.z, horizontal = Math.hypot(dx, dy);
    return {
      van: from, naar: to, afstand: round(Math.hypot(dx, dy, dz)), horizontaal: round(horizontal), hoogteverschil: round(dz),
      hellingGraden: round(Math.atan2(Math.abs(dz), horizontal) * 180 / Math.PI, 2), ...snapped,
    };
  };

  const height = (args: { x: number; y: number; straal?: number; classificatie?: number }) => {
    const radius = args.straal ?? 0.5, square = radius * radius;
    let count = 0, sum = 0, low = Infinity, high = -Infinity;
    const list = visible();
    const box = host.state().clipBox;
    if (!list.length) throw new Error('geen_wolk: er is geen zichtbare puntenwolk');
    const classes = new Set(host.state().visibleClassifications);
    for (const { entry, data } of list) {
      if (args.classificatie !== undefined && !entry.hasClassification) continue;
      const [cx, cy, cz] = data.center, p = data.positions, cls = data.classifications;
      // Scene x = X - cx and scene z = -(Y - cy); scene y = Z - cz.
      const sx = args.x - cx, sz = -(args.y - cy);
      for (let i = 0, j = 0; i < p.length; i += 3, j++) {
        const dx = p[i] - sx, dz = p[i + 2] - sz;
        if (dx * dx + dz * dz > square) continue;
        if (box && !insideClip(box, p[i], p[i + 1], p[i + 2])) continue;
        if (entry.hasClassification && !classes.has(cls[j])) continue;
        if (args.classificatie !== undefined && cls[j] !== args.classificatie) continue;
        const z = p[i + 1] + cz;
        count++; sum += z; if (z < low) low = z; if (z > high) high = z;
      }
    }
    if (!count) throw new Error(`geen_punten: geen punten binnen ${radius} m van (${args.x}, ${args.y})`);
    return { x: args.x, y: args.y, straal: radius, aantal: count, laagste: round(low), hoogste: round(high), gemiddeld: round(sum / count) };
  };

  const colors = (args: { modus: string; puntgrootte?: number }) => {
    const mode = modes[args.modus];
    host.setColorMode(mode);
    if (args.puntgrootte !== undefined) host.setPointSize(args.puntgrootte);
    const missing = !supportsColorMode(ready(), mode);
    const state = host.state();
    return { kleurmodus: modeNames[state.pointcloudColorMode], puntgrootte: state.pointcloudPointSize,
      ...(missing ? { waarschuwing: `geen wolk heeft ${args.modus}; de kleuren zeggen dan weinig` } : {}) };
  };

  const layerAt = (index: number) => {
    const layer = host.state().pointclouds[index];
    if (!layer) throw new Error('onbekende_wolk: cloud index is out of range');
    return layer;
  };
  const setActive = ({ index }: { index: number }) => {
    host.setActive(layerAt(index).id);
    return { ok: true, active: index };
  };
  const setVisible = ({ index, visible }: { index: number; visible: boolean }) => {
    host.setVisible(layerAt(index).id, visible);
    return { ok: true, index, visible };
  };

  const setClassVisible = ({ code, visible }: { code: number; visible: boolean }) => {
    const current = host.state().visibleClassifications;
    if (current.includes(code) !== visible) {
      host.setVisibleClassifications(visible ? [...current, code] : current.filter(c => c !== code));
    }
    return { ok: true, code, visible };
  };

  const setColor = ({ mode }: { mode: PointcloudColorMode }) => {
    if (!supportsColorMode(ready().filter(layer => layer.visible), mode)) {
      throw new Error('kleurmodus_niet_beschikbaar: geen zichtbare wolk heeft het gevraagde attribuut');
    }
    host.setColorMode(mode);
    return { ok: true };
  };

  const setPointSize = ({ size }: { size: number }) => {
    host.setPointSize(size);
    return { ok: true, point_size: host.state().pointcloudPointSize };
  };

  const section = (args: { soort: string; min?: World; max?: World; as?: string; waarde?: number; dikte?: number }) => {
    if (args.soort === 'uit') { host.setClipBox(null); return { doorsnede: null }; }
    const center = reference();
    let min: World, max: World;
    if (args.soort === 'box') {
      if (!args.min || !args.max) throw new Error('ongeldige_argumenten: box vraagt min en max');
      min = { x: Math.min(args.min.x, args.max.x), y: Math.min(args.min.y, args.max.y), z: Math.min(args.min.z, args.max.z) };
      max = { x: Math.max(args.min.x, args.max.x), y: Math.max(args.min.y, args.max.y), z: Math.max(args.min.z, args.max.z) };
    } else {
      if (!args.as || args.waarde === undefined) throw new Error('ongeldige_argumenten: snede vraagt as en waarde');
      const half = (args.dikte ?? 0.5) / 2, axis = args.as as keyof World;
      const far = (sign: number): World => ({ x: center[0] + sign * FAR, y: center[1] + sign * FAR, z: center[2] + sign * FAR });
      min = { ...far(-1), [axis]: args.waarde - half }; max = { ...far(1), [axis]: args.waarde + half };
    }
    const a = toScene(min, center), b = toScene(max, center);
    const box: PointcloudClipBox = { min: [a[0], a[1], Math.min(a[2], b[2])], max: [b[0], b[1], Math.max(a[2], b[2])] };
    host.setClipBox(box);
    let inside = 0;
    const classes = new Set(host.state().visibleClassifications);
    for (const { entry, data } of visible()) {
      const p = data.positions;
      for (let i = 0; i < p.length; i += 3) {
        if (entry.hasClassification && !classes.has(data.classifications[i / 3])) continue;
        if (insideClip(box, p[i], p[i + 1], p[i + 2])) inside++;
      }
    }
    return { doorsnede: clipInWorld(box, center), puntenBinnen: inside };
  };

  const cloudTool = (args: { wolk: string; zichtbaar?: boolean; actief?: boolean }) => {
    const pc = find(args.wolk);
    if (args.zichtbaar !== undefined) host.setVisible(pc.id, args.zichtbaar);
    if (args.actief) host.setActive(pc.id);
    const now = host.state().pointclouds.find(item => item.id === pc.id)!;
    return { id: now.id, bestand: now.fileName, zichtbaar: now.visible, actief: host.state().activePointcloudId === now.id };
  };

  const capture = (args: { maximaal?: number }) => {
    let max = args.maximaal ?? 512;
    for (let attempt = 0; attempt < 4; attempt++, max = Math.round(max / 2)) {
      const image = host.capture(max, 'image/png') ?? null;
      if (image === null) throw new Error('geen_beeld: de 3D-weergave is er niet (geen WebGL)');
      if (image.length <= MAX_CAPTURE_CHARS) return { afbeelding: image };
      const jpeg = host.capture(max, 'image/jpeg');
      if (jpeg && jpeg.length <= MAX_CAPTURE_CHARS) return { afbeelding: jpeg };
    }
    throw new Error('te_groot: de schermafdruk past niet');
  };

  const handlers: Record<string, (args: never) => unknown> = {
    pointcloud_clear_selection: () => {
      host.clearSelection();
      return { ok: true, selected_points: 0 };
    },
    pointcloud_clear_section: () => {
      host.setClipBox(null);
      return { ok: true };
    },
    pointcloud_set_class_visible: setClassVisible,
    pointcloud_set_active: setActive, pointcloud_set_visible: setVisible,
    pointcloud_set_color: setColor, pointcloud_set_point_size: setPointSize,
    pointcloud_stand: stand, pointcloud_camera: camera, pointcloud_meten: measure, pointcloud_hoogte: height,
    pointcloud_kleuren: colors, pointcloud_doorsnede: section, pointcloud_wolk: cloudTool, pointcloud_vastleggen: capture,
  };
  return {
    tools: () => definitions.map(def => def.name),
    definitions: async () => definitions,
    async run(name, args = {}) {
      const def = definitions.find(item => item.name === name);
      if (!def) throw new Error('onbekende_tool');
      check(args ?? {}, def.inputSchema, '');
      return handlers[name]((args ?? {}) as never);
    },
  };
}

/** Put `window.__OPDS_APP__` in place; only in the browser build, not under Tauri. */
export function installSiteAppTools(host: PointcloudHost, target: { __OPDS_APP__?: SiteAppTools } = window as never): void {
  if ('__TAURI_INTERNALS__' in target) return;
  target.__OPDS_APP__ = createSiteAppTools(host);
}
