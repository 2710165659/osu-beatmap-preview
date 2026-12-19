/* tslint:disable */
/* eslint-disable */

export class PreviewSession {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    absoluteStartMs(): number;
    backend(): string;
    beatmapSpeed(): number;
    /**
     * 用单个 `.osu` 文件的字节和 Canvas 创建轻量预览会话。
     *
     * `options`：`{ width?, height?, backend?, mods?, convert?, showCursor?, showCatcher? }`。
     */
    static create(bytes: Uint8Array, canvas: HTMLCanvasElement, options?: any | null): Promise<PreviewSession>;
    durationMs(): number;
    height(): number;
    mode(): string;
    /**
     * 按谱面绝对毫秒时间渲染一帧到 Canvas。
     *
     * 拒绝非有限值。成功提交返回 `true`，GPU 忙碌或画布暂时不可绘制返回 `false`；
     * 永久错误抛出异常。
     */
    renderAt(chart_ms: number): boolean;
    /**
     * 调整 Canvas 渲染尺寸并同步更新 core 合成尺寸。
     */
    resize(width: number, height: number): void;
    /**
     * 热切换当前会话的 Mod 列表；校验失败时保留原组合并抛出错误。
     */
    setMods(mods: any): void;
    /**
     * 切换 Catch 预览的自动接盘显示。
     */
    setShowCatcher(enabled: boolean): void;
    /**
     * 切换 Standard 预览的自动光标显示。
     */
    setShowCursor(enabled: boolean): void;
    width(): number;
}

/**
 * 解析单个 `.osu` 字节并返回谱面基础信息。
 */
export function beatmapInfo(bytes: Uint8Array): any;

/**
 * 返回指定模式在实时预览下支持的 Mod 列表（展示顺序即数组顺序）。
 *
 * `mode` 接受 `standard` / `taiko` / `catch` / `mania`（也接受 `std` 与 `ctb`）。
 */
export function supportedMods(mode: string): any;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_previewsession_free: (a: number, b: number) => void;
    readonly beatmapInfo: (a: number, b: number, c: number) => void;
    readonly previewsession_absoluteStartMs: (a: number) => number;
    readonly previewsession_backend: (a: number, b: number) => void;
    readonly previewsession_beatmapSpeed: (a: number) => number;
    readonly previewsession_create: (a: number, b: number, c: number, d: number) => number;
    readonly previewsession_durationMs: (a: number) => number;
    readonly previewsession_height: (a: number) => number;
    readonly previewsession_mode: (a: number, b: number) => void;
    readonly previewsession_renderAt: (a: number, b: number, c: number) => void;
    readonly previewsession_resize: (a: number, b: number, c: number, d: number) => void;
    readonly previewsession_setMods: (a: number, b: number, c: number) => void;
    readonly previewsession_setShowCatcher: (a: number, b: number, c: number) => void;
    readonly previewsession_setShowCursor: (a: number, b: number, c: number) => void;
    readonly previewsession_width: (a: number) => number;
    readonly supportedMods: (a: number, b: number, c: number) => void;
    readonly __wasm_bindgen_func_elem_7251: (a: number, b: number, c: number, d: number) => void;
    readonly __wasm_bindgen_func_elem_7272: (a: number, b: number, c: number, d: number) => void;
    readonly __wasm_bindgen_func_elem_1029: (a: number, b: number, c: number) => void;
    readonly __wbindgen_export: (a: number, b: number) => number;
    readonly __wbindgen_export2: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_export3: (a: number) => void;
    readonly __wbindgen_export4: (a: number, b: number) => void;
    readonly __wbindgen_add_to_stack_pointer: (a: number) => number;
    readonly __wbindgen_export5: (a: number, b: number, c: number) => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
