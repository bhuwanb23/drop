import React from "react";

export function Badge(props: { label: string }): JSX.Element {
  // BODY_MARKER_TSX
  return <span>{props.label}</span>;
}

export class Panel {
  render(): JSX.Element {
    return <div>panel</div>;
  }
}
