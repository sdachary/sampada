/* @ts-self-types="./sampada_worker_rs.d.ts" */
import * as wasm from "./sampada_worker_rs_bg.wasm";
import { __wbg_set_wasm } from "./sampada_worker_rs_bg.js";

__wbg_set_wasm(wasm);
wasm.__wbindgen_start();
export {
    ContainerStartupOptions, MinifyConfig, R2Range, __worker_init_state, fetch, scheduled
} from "./sampada_worker_rs_bg.js";
