// Main window: tell the operator when the shared folder brought in changes from another computer,
// or when both computers changed a presentation at the same time.
import { useEffect } from "react";
import { on } from "./bridge";
import { pushLog } from "./store";

export default function SharedSyncLog() {
  useEffect(
    () =>
      on("shared-sync", (n) => {
        if (n.direction === "in") pushLog("info", `☁ Updated “${n.title}” — changed on ${n.by}`);
        else if (n.direction === "conflict") pushLog("warn", `☁ ${n.message ?? `“${n.title}” was changed on two computers at once`}`);
        else if (n.direction === "error") pushLog("warn", `☁ Couldn't share “${n.title}”: ${n.message ?? "unknown error"}`);
      }),
    [],
  );
  return null;
}
