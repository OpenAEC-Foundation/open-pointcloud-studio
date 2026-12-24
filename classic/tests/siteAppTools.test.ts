// node --test tests/*.test.ts (Node 22.18+ strips the types itself)
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createSiteAppTools, installSiteAppTools, type CloudData, type PointcloudHost, type Vec3 } from '../src/assistant/siteAppTools.ts';
import type { PointcloudClipBox, PointcloudColorMode, PointcloudEntry } from '../src/state/slices/pointcloudSlice.ts';

/** World points (X east, Y north, Z up) as the parsers store them: relative to the centre, Y up. */
function cloud(points: [number, number, number, number?][], center: Vec3): CloudData {
  const positions = new Float32Array(points.length * 3), classifications = new Float32Array(points.length);
  points.forEach(([x, y, z, c = 1], i) => { positions.set([x - center[0], z - center[2], -(y - center[1])], i * 3); classifications[i] = c; });
  return { positions, intensities: new Float32Array(points.length), classifications, center };
}
function entry(id: string, fileName: string, extra: Partial<PointcloudEntry> = {}): PointcloudEntry {
  return { id, fileName, filePath: fileName, format: 'XYZ', totalPoints: 0, bounds: { minX: 0, minY: 0, minZ: 0, maxX: 0, maxY: 0, maxZ: 0 },
    hasColor: false, hasIntensity: true, hasClassification: true, visible: true, indexingProgress: 1, indexingPhase: 'Ready', transformVersion: 0, ...extra };
}
function setup(withViewer = true, sample?: CloudData) {
  const center: Vec3 = [155000, 463000, 5];
  // A ground plane at Z 0 and a small "building" (class 6) up to Z 9.
  const points: [number, number, number, number?][] = [];
  for (let x = 0; x <= 10; x++) for (let y = 0; y <= 10; y++) points.push([155000 + x, 463000 + y, 0, 2]);
  points.push([155005, 463005, 9, 6], [155005, 463005.2, 6, 6]);
  const data = new Map<string, CloudData>([['a', sample ?? cloud(points, center)]]);
  const state = {
    pointclouds: [entry('a', 'terrein.xyz', { totalPoints: data.get('a')!.positions.length / 3 }), entry('b', 'laden.las', { indexingProgress: 0.4, indexingPhase: 'Parsing' })],
    activePointcloudId: 'a' as string | null, pointcloudColorMode: 'rgb' as PointcloudColorMode, pointcloudPointSize: 2, edlEnabled: true,
    visibleClassifications: Array.from({length: 256}, (_, i) => i),
    selectedPointIndices: {} as Record<string, number[]>,
    clipBox: null as PointcloudClipBox | null,
  };
  let cam = withViewer ? { position: [0, 50, 100] as Vec3, target: [0, 0, 0] as Vec3, fov: 60 } : null;
  const captures: number[] = [];
  const host: PointcloudHost = {
    state: () => state, data: id => data.get(id),
    setColorMode: mode => { state.pointcloudColorMode = mode; },
    setPointSize: size => { state.pointcloudPointSize = size; },
    setVisible: (id, visible) => { state.pointclouds.find(pc => pc.id === id)!.visible = visible; },
    setActive: id => { state.activePointcloudId = id; },
    setVisibleClassifications: codes => { state.visibleClassifications = codes; },
    clearSelection: () => { state.selectedPointIndices = {}; },
    setClipBox: box => { state.clipBox = box; },
    camera: () => cam,
    setCamera: (position, target) => { if (!cam) return false; cam = { ...cam, position, target }; return true; },
    capture: (max, type) => { if (!cam) return null; captures.push(max); return `data:${type};base64,${'A'.repeat(max > 300 ? 2_000_000 : 1000)}`; },
  };
  return { app: createSiteAppTools(host), state, captures, data };
}

test('definitions: distinct pointcloud_ tools with a Dutch description and an object schema', async () => {
  const { app } = setup();
  const definitions = await app.definitions();
  assert.equal(new Set(definitions.map(def => def.name)).size, definitions.length);
  assert.deepEqual(app.tools(), definitions.map(def => def.name));
  for (const def of definitions) {
    assert.match(def.name, /^pointcloud_[a-z_]+$/);
    assert.ok(def.description.length > 20);
    assert.equal(def.inputSchema.type, 'object');
  }
  assert.ok(app.tools().includes('pointcloud_stand') && app.tools().includes('pointcloud_vastleggen'));
});

test('arguments are checked and errors are short codes', async () => {
  const { app } = setup();
  await assert.rejects(app.run('pointcloud_nope'), /^Error: onbekende_tool$/);
  await assert.rejects(app.run('pointcloud_stand', { x: 1 }), /ongeldige_argumenten: argumenten kent x niet/);
  await assert.rejects(app.run('pointcloud_kleuren', { modus: 'regenboog' }), /ongeldige_argumenten: modus moet een van/);
  await assert.rejects(app.run('pointcloud_meten', { van: { x: 0, y: 0, z: 0 } }), /mist naar/);
  await assert.rejects(app.run('pointcloud_meten', { van: { x: 0, y: 0 }, naar: { x: 1, y: 1, z: 1 } }), /van mist z/);
  await assert.rejects(app.run('pointcloud_hoogte', { x: 1, y: 1, straal: 0 }), /straal moet minstens/);
  await assert.rejects(app.run('pointcloud_hoogte', { x: 0, y: 0 }), /^Error: geen_punten/);
  await assert.rejects(app.run('pointcloud_wolk', { wolk: 'laden.las', actief: true }), /onbekende_wolk/);
  await assert.rejects(app.run('pointcloud_doorsnede', { soort: 'snede', as: 'z' }), /snede vraagt as en waarde/);
  await assert.rejects(app.run('pointcloud_camera', { aanzicht: 'boven', positie: { x: 0, y: 0, z: 0 } }), /positie en doel horen samen/);
});

test('unknown arguments name the accepted fields before any change', async () => {
  const { app } = setup();
  const before = await app.run('pointcloud_stand');
  await assert.rejects(app.run('pointcloud_set_point_size', { szie: 4 }),
    /argumenten kent szie niet\. Toegestane velden: size\./);
  await assert.rejects(app.run('pointcloud_camera', { positie: { x: 1, y: 2, zz: 3 }, doel: { x: 0, y: 0, z: 0 } }),
    /positie kent zz niet\. Toegestane velden: x, y, z\./);
  await assert.rejects(app.run('pointcloud_stand', { extra: true }),
    /argumenten kent extra niet\. Deze opdracht heeft geen parameters\./);
  assert.deepEqual(await app.run('pointcloud_stand'), before);
  assert.deepEqual(await app.run('pointcloud_set_point_size', { size: 4 }), { ok: true, point_size: 4 });
});

test('stand reports clouds in file coordinates, loading clouds and attributes', async () => {
  const { app } = setup();
  const out = await app.run('pointcloud_stand') as Record<string, any>;
  assert.equal(out.wolken.length, 2);
  assert.deepEqual(out.wolken[0].begrenzing, { min: { x: 155000, y: 463000, z: 0 }, max: { x: 155010, y: 463010, z: 9 } });
  assert.deepEqual(out.wolken[0].attributen, { rgb: false, intensiteit: true, classificatie: true });
  assert.equal(out.wolken[0].actief, true);
  assert.deepEqual(out.wolken[1].laden, { voortgang: 0.4, fase: 'Parsing' });
  assert.equal(out.wolken[1].begrenzing, undefined);
  assert.equal(out.kleurmodus, 'rgb');
  assert.deepEqual(out.camera.positie, { x: 155000, y: 462900, z: 55 });
  assert.equal(out.doorsnede, null);
  assert.doesNotThrow(() => JSON.stringify(out));
});

test('stand reports the sorted union of actual class codes across loaded layers', async () => {
  const { app, state, data } = setup();
  const codes = async () => (await app.run('pointcloud_stand') as { sampled_classes: number[] }).sampled_classes;
  const other = cloud([[0, 0, 0, 200], [1, 0, 0, 0], [2, 0, 0, 2]], [0, 0, 0]);
  data.set('b', other);
  assert.deepEqual(await codes(), [2, 6]); // The second layer is still loading.
  Object.assign(state.pointclouds[1], { indexingProgress: 1, visible: false });
  assert.deepEqual(await codes(), [0, 2, 6, 200]);
  other.classifications = new Float32Array([6, 6, 6]);
  assert.deepEqual(await codes(), [2, 6]);
  state.pointclouds = [];
  assert.deepEqual(await codes(), []);
});

test('a cloud without classification contributes no placeholder codes or class-filtered heights', async () => {
  const { app, state } = setup(true, cloud([[0, 0, 7, 0]], [0, 0, 0]));
  const query = { x: 0, y: 0, classificatie: 0 };
  assert.equal((await app.run('pointcloud_hoogte', query) as { hoogste: number }).hoogste, 7);
  state.pointclouds[0].hasClassification = false;
  assert.deepEqual((await app.run('pointcloud_stand') as { sampled_classes: number[] }).sampled_classes, []);
  await assert.rejects(app.run('pointcloud_hoogte', query), /geen_punten/);
  assert.equal((await app.run('pointcloud_hoogte', { x: 0, y: 0 }) as { hoogste: number }).hoogste, 7);
});

test('no cloud and no viewer give clear refusals', async () => {
  const { app, state } = setup(false);
  await assert.rejects(app.run('pointcloud_camera', { aanzicht: 'boven' }), /^Error: geen_beeld/);
  await assert.rejects(app.run('pointcloud_vastleggen'), /^Error: geen_beeld/);
  state.pointclouds = [];
  await assert.rejects(app.run('pointcloud_doorsnede', { soort: 'box', min: { x: 0, y: 0, z: 0 }, max: { x: 1, y: 1, z: 1 } }), /^Error: geen_wolk/);
  assert.deepEqual((await app.run('pointcloud_stand') as { wolken: unknown[] }).wolken, []);
});

test('camera views look at the centre from the right side', async () => {
  const { app } = setup();
  const top = await app.run('pointcloud_camera', { aanzicht: 'boven' }) as { positie: any; doel: any };
  assert.deepEqual(top.doel, { x: 155005, y: 463005, z: 4.5 });
  assert.equal(top.positie.x, 155005); assert.ok(top.positie.z > 20); assert.ok(Math.abs(top.positie.y - 463005) < 0.1);
  const front = await app.run('pointcloud_camera', { aanzicht: 'voor' }) as { positie: any };
  assert.ok(front.positie.y < 463005 - 10); assert.equal(front.positie.z, 4.5);
  const left = await app.run('pointcloud_camera', { aanzicht: 'links' }) as { positie: any };
  assert.ok(left.positie.x < 155005 - 10);
  const free = await app.run('pointcloud_camera', { positie: { x: 155020, y: 463020, z: 30 }, doel: { x: 155005, y: 463005, z: 0 } });
  assert.deepEqual(free, { positie: { x: 155020, y: 463020, z: 30 }, doel: { x: 155005, y: 463005, z: 0 } });
});

test('measuring between points, with snapping to the cloud', async () => {
  const { app } = setup();
  const plain = await app.run('pointcloud_meten', { van: { x: 155000, y: 463000, z: 0 }, naar: { x: 155003, y: 463004, z: 12 } }) as Record<string, number>;
  assert.equal(plain.afstand, 13); assert.equal(plain.horizontaal, 5); assert.equal(plain.hoogteverschil, 12);
  assert.equal(plain.hellingGraden, 67.38);
  const snapped = await app.run('pointcloud_meten', { van: { x: 155000.2, y: 463000.1, z: 0.3 }, naar: { x: 155005, y: 463005, z: 8.5 }, vastklikken: true }) as Record<string, any>;
  assert.deepEqual(snapped.van, { x: 155000, y: 463000, z: 0 });
  assert.deepEqual(snapped.naar, { x: 155005, y: 463005, z: 9 });
  assert.equal(snapped.hoogteverschil, 9);
  assert.ok(snapped.vastgeklikt.van > 0 && snapped.vastgeklikt.naar === 0.5);
});

test('height around a point, all classes or one', async () => {
  const { app } = setup();
  const all = await app.run('pointcloud_hoogte', { x: 155005, y: 463005, straal: 0.5 }) as Record<string, number>;
  assert.deepEqual(all, { x: 155005, y: 463005, straal: 0.5, aantal: 3, laagste: 0, hoogste: 9, gemiddeld: 5 });
  const ground = await app.run('pointcloud_hoogte', { x: 155005, y: 463005, straal: 1.5, classificatie: 2 }) as Record<string, number>;
  assert.equal(ground.hoogste, 0); assert.equal(ground.aantal, 9);
});

test('colouring by attribute, with a warning for a missing attribute', async () => {
  const { app, state } = setup();
  assert.deepEqual(await app.run('pointcloud_kleuren', { modus: 'hoogte', puntgrootte: 3 }), { kleurmodus: 'hoogte', puntgrootte: 3 });
  assert.equal(state.pointcloudColorMode, 'elevation');
  const rgb = await app.run('pointcloud_kleuren', { modus: 'rgb' }) as { waarschuwing?: string };
  assert.match(rgb.waarschuwing!, /rgb/);
  await app.run('pointcloud_kleuren', { modus: 'classificatie' });
  assert.equal(state.pointcloudColorMode, 'classification');
});

test('a clip box and a section in file coordinates, and off again', async () => {
  const { app, state } = setup();
  const box = await app.run('pointcloud_doorsnede', { soort: 'box', min: { x: 155004, y: 463004, z: -1 }, max: { x: 155006, y: 463006, z: 10 } }) as Record<string, any>;
  assert.equal(box.puntenBinnen, 11);
  assert.deepEqual(box.doorsnede, { min: { x: 155004, y: 463004, z: -1 }, max: { x: 155006, y: 463006, z: 10 } });
  // Scene: x = X - cx, y = Z - cz, z = -(Y - cy).
  assert.deepEqual(state.clipBox, { min: [4, -6, -6], max: [6, 5, -4] });
  const slice = await app.run('pointcloud_doorsnede', { soort: 'snede', as: 'z', waarde: 7.5, dikte: 3 }) as Record<string, any>;
  assert.equal(slice.puntenBinnen, 2);
  assert.deepEqual(slice.doorsnede, { min: { x: null, y: null, z: 6 }, max: { x: null, y: null, z: 9 } });
  const stand = await app.run('pointcloud_stand') as { doorsnede: unknown };
  assert.deepEqual(stand.doorsnede, slice.doorsnede);
  assert.deepEqual(await app.run('pointcloud_doorsnede', { soort: 'uit' }), { doorsnede: null });
  assert.equal(state.clipBox, null);
});

test('visibility and the active cloud', async () => {
  const { app, state } = setup();
  assert.deepEqual(await app.run('pointcloud_wolk', { wolk: 'terrein.xyz', zichtbaar: false }), { id: 'a', bestand: 'terrein.xyz', zichtbaar: false, actief: true });
  await assert.rejects(app.run('pointcloud_hoogte', { x: 155005, y: 463005 }), /geen_wolk/);
  await app.run('pointcloud_wolk', { wolk: 'a', zichtbaar: true });
  assert.equal(state.pointclouds[0].visible, true);
});

test('capture shrinks until it fits and falls back from PNG', async () => {
  const { app, captures } = setup();
  const shot = await app.run('pointcloud_vastleggen') as { afbeelding: string };
  assert.match(shot.afbeelding, /^data:image\/png;base64,/);
  assert.deepEqual(captures, [512, 512, 256]);
});

test('installs on a browser window, not under Tauri', () => {
  const { app } = setup(); void app;
  const browser: { __OPDS_APP__?: unknown } = {};
  installSiteAppTools({} as PointcloudHost, browser as never);
  assert.equal(typeof (browser.__OPDS_APP__ as { run: unknown }).run, 'function');
  const tauri: { __OPDS_APP__?: unknown; __TAURI_INTERNALS__: object } = { __TAURI_INTERNALS__: {} };
  installSiteAppTools({} as PointcloudHost, tauri as never);
  assert.equal(tauri.__OPDS_APP__, undefined);
});

test('a section built from the reported extent includes its exact boundary points', async () => {
  const center: Vec3 = [155000, 463000, 5];
  const points: [number, number, number][] = [
    [155000.0004, 462999.9996, 5.0004], [155001.0004, 463001.0004, 6.0004],
  ];
  const { app: tools } = setup(true, cloud(points, center));
  const scene = await tools.run('pointcloud_stand') as { wolken: { begrenzing: { min: object; max: object } }[] };
  const box = scene.wolken[0].begrenzing;
  const section = await tools.run('pointcloud_doorsnede', { soort: 'box', ...box });
  assert.deepEqual(section, { doorsnede: box, puntenBinnen: 2 });
});

test('section counts, heights and snapping use the same inclusive scene box across differently centred layers', async () => {
  const { app, state, data } = setup(true, cloud([[0, 0, 0], [1, 0, 0]], [0, 0, 0]));
  const origin: Vec3 = [100, 200, 300];
  data.set('b', cloud([[100, 200, 300], [101, 200, 300]], origin));
  state.pointclouds[1].indexingProgress = 1;

  const start = { x: 0, y: 0, z: 0 };
  const end = { x: 1, y: 0, z: 0 };
  const cut = (min: typeof start, max: typeof start) => app.run('pointcloud_doorsnede', { soort: 'box', min, max });
  const snap = () => app.run('pointcloud_meten', { van: start, naar: end, vastklikken: true }) as Promise<{ van: typeof start }>;
  const height = () => app.run('pointcloud_hoogte', { x: 100, y: 200, straal: 2 }) as Promise<{ aantal: number }>;

  assert.deepEqual(await cut(end, end), { doorsnede: { min: end, max: end }, puntenBinnen: 2 });
  assert.deepEqual((await snap()).van, end);
  assert.equal((await height()).aantal, 1);

  const outside = { ...end, x: 2 };
  await cut(outside, outside);
  await assert.rejects(snap(), /geen_punten/);
  await assert.rejects(height(), /geen_punten/);
  assert.equal((await app.run('pointcloud_meten', { van: start, naar: end }) as { afstand: number }).afstand, 1);
  await app.run('pointcloud_doorsnede', { soort: 'uit' });
  assert.deepEqual((await snap()).van, start);
  assert.equal((await height()).aantal, 2);
});

test('measurements include a point on the edge as uploaded to the float32 shader', async () => {
  const { app } = setup(true, cloud([[1, 0, 0]], [0, 0, 0]));
  const corner = { x: 1 + 1e-8, y: 0, z: 0 };
  const result = await app.run('pointcloud_doorsnede', { soort: 'box', min: corner, max: corner }) as { puntenBinnen: number };
  assert.equal(result.puntenBinnen, 1);
  const height = await app.run('pointcloud_hoogte', { x: 1, y: 0 }) as { aantal: number };
  assert.equal(height.aantal, 1);
});

test('native point size and color commands change independent settings and enforce native input ranges', async () => {
  const { app, state } = setup();
  for (const size of [0.1, 3.5, 20]) {
    assert.deepEqual(await app.run('pointcloud_set_point_size', { size }), { ok: true, point_size: size });
  }
  assert.equal(state.pointcloudColorMode, 'rgb');
  for (const size of [0, 20.1, NaN, '2']) {
    await assert.rejects(app.run('pointcloud_set_point_size', { size }), /ongeldige_argumenten/);
  }
  await assert.rejects(app.run('pointcloud_set_color', { mode: 'hoogte' }), /ongeldige_argumenten/);
  for (const mode of ['elevation', 'intensity', 'classification']) {
    assert.deepEqual(await app.run('pointcloud_set_color', { mode }), { ok: true });
    assert.equal(state.pointcloudColorMode, mode);
  }
  assert.equal(state.pointcloudPointSize, 20);
});

test('native color availability uses visible loaded clouds and permits choosing a mode for an empty view', async () => {
  const { app, state } = setup();
  state.pointclouds[1].hasColor = true; // Still loading.
  await app.run('pointcloud_set_color', { mode: 'elevation' });
  await assert.rejects(app.run('pointcloud_set_color', { mode: 'rgb' }), /kleurmodus_niet_beschikbaar/);
  assert.equal(state.pointcloudColorMode, 'elevation');
  state.pointclouds[0].visible = false;
  assert.deepEqual(await app.run('pointcloud_set_color', { mode: 'rgb' }), { ok: true });
});

test('native layer commands use the indices reported by stand, including hidden layers', async () => {
  const { app, state } = setup();
  const status = () => app.run('pointcloud_stand') as Promise<{ wolken: { id: string; index: number }[] }>;
  assert.deepEqual((await status()).wolken.map(layer => layer.index), [0, 1]);
  const second = state.pointclouds[1];
  assert.deepEqual(await app.run('pointcloud_set_visible', { index: 1, visible: false }), { ok: true, index: 1, visible: false });
  assert.equal(second.visible, false);
  assert.deepEqual(await app.run('pointcloud_set_active', { index: 1 }), { ok: true, active: 1 });
  assert.equal(state.activePointcloudId, second.id);
  assert.equal(second.visible, false);

  for (const index of [-1, 0.5, '0', 2]) {
    await assert.rejects(app.run('pointcloud_set_active', { index }));
    await assert.rejects(app.run('pointcloud_set_visible', { index, visible: true }));
  }
  assert.equal(state.activePointcloudId, second.id);
  assert.equal(second.visible, false);
  state.pointclouds.shift();
  assert.deepEqual((await status()).wolken.map(({ id, index }) => [id, index]), [[second.id, 0]]);
  assert.deepEqual(await app.run('pointcloud_set_visible', { index: 0, visible: true }), { ok: true, index: 0, visible: true });
  assert.equal(second.visible, true);
});

test('the class filter applies to heights, snapping and sections while retaining sampled codes', async () => {
  const { app } = setup();
  const at = { x: 155005, y: 463005, z: 9 };
  assert.deepEqual(await app.run('pointcloud_set_class_visible', {code: 6, visible: false}), {ok: true, code: 6, visible: false});
  await app.run('pointcloud_set_class_visible', {code: 6, visible: false});
  const state = await app.run('pointcloud_stand') as { hidden_classes: number[]; sampled_classes: number[] };
  assert.deepEqual(state.hidden_classes, [6]);
  assert.deepEqual(state.sampled_classes, [2, 6]);
  const height = await app.run('pointcloud_hoogte', { x: at.x, y: at.y, straal: 0.1 }) as { hoogste: number };
  assert.equal(height.hoogste, 0);
  const measure = await app.run('pointcloud_meten', { van: at, naar: { ...at, x: at.x + 1 }, vastklikken: true }) as { van: { z: number } };
  assert.equal(measure.van.z, 0);
  const box = { soort: 'box', min: { ...at, z: 8 }, max: { ...at, z: 10 } };
  assert.equal((await app.run('pointcloud_doorsnede', box) as { puntenBinnen: number }).puntenBinnen, 0);
  await app.run('pointcloud_set_class_visible', {code: 6, visible: true});
  assert.equal((await app.run('pointcloud_doorsnede', box) as { puntenBinnen: number }).puntenBinnen, 1);
});

test('filtering class zero keeps layers without classification and accepts the full byte range', async () => {
  const { app, state } = setup(true, cloud([[155005, 463005, 0, 0], [155005, 463005, 9, 0]], [155005, 463005, 5]));
  state.pointclouds[0].hasClassification = false;
  await app.run('pointcloud_set_class_visible', {code: 0, visible: false});
  await app.run('pointcloud_set_class_visible', {code: 255, visible: false});
  assert.deepEqual((await app.run('pointcloud_stand') as {hidden_classes: number[]}).hidden_classes, [0, 255]);
  for (const code of [-1, 256, 2.5]) await assert.rejects(app.run('pointcloud_set_class_visible', { code, visible: false }));
  assert.equal((await app.run('pointcloud_hoogte', {x: 155005, y: 463005, straal: 0.1}) as {aantal: number}).aantal, 2);
});

test('desktop camera presets preserve the chosen orbit point and distance', async () => {
  const { app } = setup();
  const doel = { x: 155002, y: 463003, z: -1 }, positie = { x: 155005, y: 462999, z: 11 };
  await app.run('pointcloud_camera', { doel, positie });
  const scene = async () => (await app.run('pointcloud_stand') as {camera: {positie: typeof positie; doel: typeof doel}}).camera;
  for (const [preset, axis] of Object.entries({
    top: [0, 0, 1], bottom: [0, 0, -1], front: [0, -1, 0], back: [0, 1, 0], left: [-1, 0, 0], right: [1, 0, 0],
    isometric: [Math.cos(-0.8) * Math.cos(0.6), Math.sin(-0.8) * Math.cos(0.6), Math.sin(0.6)],
  })) {
    assert.deepEqual(await app.run('pointcloud_camera', {preset}), {ok: true, view: preset.toUpperCase()});
    const result = await scene();
    assert.deepEqual(result.doel, doel);
    for (const [i, k] of (['x','y','z'] as const).entries()) assert.ok(Math.abs(result.positie[k] - doel[k] - axis[i] * 13) <= 0.001);
  }
  const last = await scene();
  for (const args of [{ preset: 'sideways' }, { preset: 'top', aanzicht: 'boven' }, { preset: 'top', positie, doel }]) {
    await assert.rejects(app.run('pointcloud_camera', args), /ongeldige_argumenten/);
    assert.deepEqual(await scene(), last);
  }
});

test('desktop clear commands reset only the requested state and work when it is already empty', async () => {
  const { app, state } = setup(false);
  await app.run('pointcloud_doorsnede', { soort: 'box', min: { x: 1, y: 1, z: 1 }, max: { x: 2, y: 2, z: 2 } });
  const box = state.clipBox;
  state.selectedPointIndices = { a: [0, 3], b: [1] };
  await assert.rejects(app.run('pointcloud_clear_selection', { index: 0 }), /ongeldige_argumenten/);
  assert.deepEqual(state.selectedPointIndices, { a: [0, 3], b: [1] });
  for (let i = 0; i < 2; i++) {
    assert.deepEqual(await app.run('pointcloud_clear_selection'), { ok: true, selected_points: 0 });
    assert.deepEqual(state.selectedPointIndices, {});
    assert.deepEqual(state.clipBox, box);
  }
  state.selectedPointIndices = { a: [0] };
  await assert.rejects(app.run('pointcloud_clear_section', { enabled: false }), /ongeldige_argumenten/);
  assert.deepEqual(state.clipBox, box);
  for (let i = 0; i < 2; i++) {
    assert.deepEqual(await app.run('pointcloud_clear_section'), { ok: true });
    assert.equal(state.clipBox, null);
    assert.deepEqual(state.selectedPointIndices, { a: [0] });
  }
});
