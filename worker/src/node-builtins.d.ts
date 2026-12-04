// Node built-ins used ONLY by the tests.
//
// node:sqlite gives the balance test a real SQLite (the SQL is the thing
// under test and a mock would only test the mock). node:fs/url/path give the
// schema guard its two inputs: the migrations and the worker source.
//
// Neither is a Worker dependency: the Workers type set does not carry them,
// no @types/node is installed on purpose, and none of these modules is ever
// bundled into the Worker.

declare module 'node:sqlite' {
  export interface StatementSync {
    run(...params: unknown[]): { changes: number | bigint; lastInsertRowid: number | bigint };
    all(...params: unknown[]): unknown[];
    get(...params: unknown[]): unknown;
  }

  export class DatabaseSync {
    constructor(path: string);
    exec(sql: string): void;
    prepare(sql: string): StatementSync;
    close(): void;
  }
}

declare module 'node:fs' {
  export function readFileSync(path: string, encoding: string): string;
  export function readdirSync(path: string): string[];
  export function statSync(path: string): { isDirectory(): boolean };
}

declare module 'node:url' {
  export function fileURLToPath(url: string | URL): string;
}

declare module 'node:path' {
  export function join(...parts: string[]): string;
}

interface ImportMeta {
  url: string;
}
