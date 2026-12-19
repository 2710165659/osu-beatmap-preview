// 本地 .osk 皮肤在浏览器内读取为字节, 原样交给 WASM 解析.
export async function readSkinFile(file) {
  if (!/\.osk$/i.test(file?.name ?? '')) throw new Error('请选择 .osk 皮肤文件');
  return { bytes: new Uint8Array(await file.arrayBuffer()), name: file.name };
}

export function createSkinInput(state) {
  let current = null;
  return {
    current: () => current ? current.bytes : null,
    set(skin) {
      current = skin;
      state.skinName = skin ? skin.name : '';
    },
    clear() {
      current = null;
      state.skinName = '';
    },
  };
}
