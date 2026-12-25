import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createSkinInput, readLegacySkin, readSkinFile } from '../src/skin/load.js';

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

test('内置皮肤加载失败保留当前选择，切换本地皮肤和移除时清除选中状态', async (t) => {
  const state = {};
  const input = createSkinInput(state);
  const request = t.mock.method(globalThis, 'fetch', async () => new Response(new Uint8Array([80, 75, 3, 4])));
  input.set(await readLegacySkin());
  assert.equal(state.legacySkin, true);
  request.mock.mockImplementation(async () => new Response('<html>'));
  await assert.rejects(readLegacySkin(), /无效/);
  assert.equal(state.skinName, 'Legacy');
  input.set({ name: 'custom.osk', bytes: input.current() });
  assert.equal(state.legacySkin, false);
  input.clear();
  assert.equal(input.current(), null);
});
