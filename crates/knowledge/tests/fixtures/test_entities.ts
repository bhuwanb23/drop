import { helper } from "./helper";

/** Greets someone. */
export function greet(name: string): string {
  // BODY_MARKER_TS
  return helper(name);
}

export class Widget {
  render(): string {
    return "widget";
  }

  private secret(): string {
    return "s";
  }
}

export interface Drawable {
  draw(): void;
}

export type Alias = string;

export enum Mode {
  On,
  Off,
}

const arrowFn = (x: number): number => {
  return x + 1;
};

function plain(): void {
  greet("hi");
}
