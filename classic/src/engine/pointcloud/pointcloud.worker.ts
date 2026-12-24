import type { WorkerRequest, WorkerResponse } from './workerProtocol';
import { parsePointcloudBuffer } from './parsePointcloudBuffer';

declare function postMessage(message: unknown, options?: StructuredSerializeOptions): void;

function post(msg: WorkerResponse, transfer?: Transferable[]) {
  if (transfer) {
    postMessage(msg, { transfer });
  } else {
    postMessage(msg);
  }
}

self.onmessage = async (e: MessageEvent<WorkerRequest>) => {
  const req = e.data;
  if (req.type !== 'parse') return;

  const { id, extension, buffer } = req;

  post({ type: 'progress', id, phase: 'Parsing...', percent: 10 });
  console.time(`[worker] parse ${extension}`);

  try {
    const parsed = await parsePointcloudBuffer(extension, buffer);

    console.timeEnd(`[worker] parse ${extension}`);
    console.log(`[worker] parsed ${parsed.positions.length / 3} points`);
    post({ type: 'progress', id, phase: 'Transferring data...', percent: 90 });

    const transferables: Transferable[] = [
      parsed.positions.buffer,
      parsed.colors.buffer,
      parsed.intensities.buffer,
      parsed.classifications.buffer,
    ];
    if (parsed.indices) {
      transferables.push(parsed.indices.buffer);
    }

    post({ type: 'result', id, data: parsed }, transferables);
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    post({ type: 'error', id, message });
  }
};
