// Written by simpleharness, and written anew with each new command. What a command can do in this version, for your editor.

declare module "app" {
  /** What stands behind the name. Words in quotation marks are one. */
  export const args: { readonly text: string; readonly words: readonly string[] };

  export type Mode = "read" | "write" | "autopilot";

  export interface Reply {
    /** What the agent said last. */
    text: string;
    agent: string;
    model: string | null;
    /** The turn can also end without being done, and then `text` is what was said until then. */
    ended: "done" | "stopped" | "failed" | "limit";
    /** Why it was not done. */
    error: string | null;
  }

  /** The chat in which the command was started. All but `fill` needs `uses: { chat: "read" }`, and `send` needs `"send"`. */
  export const chat: {
    readonly id: string;
    /** This and the next three as they were when the command began. */
    readonly name: string;
    readonly agent: string;
    readonly model: string | null;
    readonly mode: Mode;
    /** Begins a turn of its own, once the agent that works is done, and gives its answer when that turn is over. */
    send(
      text: string,
      options?: { agent?: string; model?: string; plan?: boolean; skill?: string; files?: string[] },
    ): Promise<Reply>;
    /** Only into the message box. You send it. */
    fill(text: string): void;
    last(): Promise<Reply | null>;
    changes(): Promise<{ path: string; added: number; removed: number }[]>;
  };

  /** Needs `uses: { chats: "open" }`. */
  export const chats: {
    /** A new chat in this project. The text waits in its box, and you send it. */
    open(text?: string): Promise<void>;
  };

  /** You. Each question gives `null`, or `false`, if you close it. All of it needs an open window. */
  export const you: {
    ask(question: string, options?: { placeholder?: string }): Promise<string | null>;
    choose<T>(question: string, choices: readonly (T | { label: string; about?: string; value: T })[]): Promise<T | null>;
    confirm(question: string, options?: { yes?: string; no?: string }): Promise<boolean>;
    /** A line in the chat. */
    tell(text: string): void;
    /** A notice of Windows, unless you look at the chat. */
    notify(title: string, text?: string): void;
  };

  /** The folder of the project. Needs `uses: { project: { read, write, run } }`, each for what it names. */
  export const project: {
    readonly name: string;
    readonly folder: string;
    read(path: string): Promise<string>;
    write(path: string, text: string): Promise<void>;
    /** `from` has to be in the file exactly once. The file has to be in `read` and in `write`. */
    edit(path: string, from: string, to: string): Promise<void>;
    /** Without what `.gitignore` names. `*.toml` finds them in every folder. */
    find(pattern: string): Promise<string[]>;
    /** A regular expression, in the files that the command may read. */
    search(pattern: string, options?: { in?: string }): Promise<{ path: string; line: number; text: string }[]>;
    /**
     * Without a shell: each argument arrives as it is. Without `seconds` it waits until the program is done. In the background it
     * gives `null` for the code at once. It finds each of `secrets` in the environment variable of that name, and what it prints of
     * their values is `[hidden]`. Each needs `uses: { secrets: { GITHUB_TOKEN: "what it is for" } }`.
     */
    run(
      program: string,
      args?: readonly string[],
      options?: { folder?: string; seconds?: number; background?: boolean; secrets?: readonly string[] },
    ): Promise<{ code: number | null; output: string }>;
  };

  /** Kept between two runs, for this command alone: in this project, or everywhere if it is one of your own. 1 MB in all. */
  export const store: {
    get(key: string): Promise<any>;
    set(key: string, value: any): Promise<void>;
    delete(key: string): Promise<void>;
  };

  /**
   * A line in the chat. `{ image: "out/boat.png" }` shows that picture of the project, and `{ markdown: "**Done.**" }` a text as a
   * reply has it, with headings, lists, tables, code, links and pictures. Returning one of these shows it as well. Anything else
   * that is no text is shown as JSON.
   */
  export function show(value: any): void;

  /** What fails throws one of these. */
  export class AppError extends Error {
    readonly code: "denied" | "stopped" | "not-in-manifest" | "not-found" | "limit" | "offline" | "failed";
  }
}
