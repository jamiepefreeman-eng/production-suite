// A text box for a comma-separated list (aliases, other names). While it has focus it keeps exactly what is
// typed — re-joining the parsed list on every keystroke used to swallow the comma, so a second name could
// never be started. The parsed list is still saved as you type.

import { useState } from "react";

export function parseList(text: string): string[] {
  return text
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

export default function ListInput({
  value,
  onChange,
  placeholder,
  title,
  className,
}: {
  value: string[];
  onChange: (list: string[]) => void;
  placeholder?: string;
  title?: string;
  className?: string;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <input
      className={className}
      value={draft ?? value.join(", ")}
      placeholder={placeholder}
      title={title ?? "Separate names with commas"}
      onFocus={() => setDraft(value.join(", "))}
      onChange={(e) => {
        setDraft(e.target.value);
        const list = parseList(e.target.value);
        if (list.join("\u0001") !== value.join("\u0001")) onChange(list);
      }}
      onBlur={() => setDraft(null)}
    />
  );
}
