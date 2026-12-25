// 本地 .osk 皮肤在浏览器内读取为字节，原样交给 WASM 解析。
export async function readSkinFile(file) {
  if (!/\.osk$/i.test(file?.name ?? '')) throw new Error('请选择 .osk 皮肤文件');
  return { bytes: new Uint8Array(await file.arrayBuffer()), name: file.name };
}

// 内置包与本地 .osk 走同一解码路径，只有用户选择时才读取。
export async function readLegacySkin() {
  const response = await fetch('/legacy.osk');
  if (!response.ok) throw new Error(`Legacy 皮肤读取失败（HTTP ${response.status}）`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes[0] !== 0x50 || bytes[1] !== 0x4b) throw new Error('Legacy 皮肤包无效');
  return { bytes, name: 'Legacy', legacy: true };
}

export function createSkinInput(state) {
  let current = null;
  return {
    current: () => current ? current.bytes : null,
    matches(bytes) {
      const previous = current?.bytes;
      if (previous?.length !== bytes.length) return false;
      for (let i = 0; i < bytes.length; i++) {
        if (previous[i] !== bytes[i]) return false;
      }
      return true;
    },
    set(skin) {
      current = skin;
      state.skinName = skin ? skin.name : '';
      state.legacySkin = Boolean(skin?.legacy);
    },
    clear() {
      current = null;
      state.skinName = '';
      state.legacySkin = false;
    },
  };
}
