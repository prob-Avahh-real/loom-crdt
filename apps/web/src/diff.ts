/** Split a JavaScript string into Unicode scalar values. */
export function scalars(text: string): string[] {
  return Array.from(text);
}

export interface TextEdit {
  index: number;
  removed: number;
  inserted: string;
}

/**
 * Diff two editor strings by common prefix and suffix.
 * Indexes are Unicode scalar offsets, matching the Rust CRDT.
 */
export function diffText(previous: string, next: string): TextEdit {
  const a = scalars(previous);
  const b = scalars(next);
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) {
    start += 1;
  }
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA -= 1;
    endB -= 1;
  }
  return {
    index: start,
    removed: endA - start,
    inserted: b.slice(start, endB).join(""),
  };
}
