import { util } from "./util";

export function run(task) {
  // BODY_MARKER_JS
  return util(task);
}

class Runner {
  start() {
    run("go");
  }
}

const go = (input) => input.length;
