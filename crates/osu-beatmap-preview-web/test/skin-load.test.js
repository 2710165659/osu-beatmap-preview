import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createSkinInput, readSkinFile } from '../src/skin/load.js';

test('重复选择皮肤按文件内容判断，同名同大小的修改仍生效', async () => {
  const state = {};
  const input = createSkinInput(state);
  const file = (name, bytes) => ({ name, arrayBuffer: async () => Uint8Array.from(bytes).buffer });
  input.set(await readSkinFile(file('test.OSK', [1, 2, 3])));
  assert.ok(input.matches((await readSkinFile(file('copy.osk', [1, 2, 3]))).bytes));
  assert.ok(!input.matches((await readSkinFile(file('test.OSK', [1, 2, 4]))).bytes));
  await assert.rejects(readSkinFile(file('invalid.png', [])), /osk/);
  assert.equal(state.skinName, 'test.OSK');
  input.clear();
  assert.ok(!input.matches(new Uint8Array([1, 2, 3])));
});
