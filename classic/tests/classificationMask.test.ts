import { test } from 'node:test';
import assert from 'node:assert/strict';
import { classificationMask } from '../src/engine/pointcloud/LASParser.ts';

test('LAS classification flags are separate from class codes in legacy 1.1+ formats', () => {
  for (const minor of [1, 2, 3, 4]) {
    for (const format of [0, 1, 2, 3, 4, 5]) {
      assert.equal(226 & classificationMask(minor, format), 2);
    }
  }
  assert.equal(226 & classificationMask(0, 0), 226);
  for (const format of [6, 7, 8, 9, 10]) {
    assert.equal(226 & classificationMask(4, format), 226);
  }
});
