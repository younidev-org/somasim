// Reuse decoded exports across nearby steps and coalesce requests for the same data.
interface Entry<T> {
  promise: Promise<T>;
  bytes: number;
}

export class DatasetCache<T> {
  private readonly entries = new Map<string, Entry<T>>();

  constructor(private readonly maxBytes: number, private readonly maxEntries: number) {}

  load(key: string, read: () => Promise<{ data: T; bytes: number }>): Promise<T> {
    const hit = this.entries.get(key);
    if (hit) {
      this.entries.delete(key);
      this.entries.set(key, hit);
      return hit.promise;
    }
    const entry: Entry<T> = {
      bytes: 0,
      promise: read().then(({ data, bytes }) => {
        entry.bytes = bytes;
        if (bytes > this.maxBytes) {
          if (this.entries.get(key) === entry) this.entries.delete(key);
        } else this.trim();
        return data;
      }, error => {
        if (this.entries.get(key) === entry) this.entries.delete(key);
        throw error;
      }),
    };
    this.entries.set(key, entry);
    this.trim();
    return entry.promise;
  }

  private trim() {
    let bytes = 0;
    for (const entry of this.entries.values()) bytes += entry.bytes;
    for (const [key, entry] of this.entries) {
      if (this.entries.size <= this.maxEntries && bytes <= this.maxBytes) break;
      this.entries.delete(key);
      bytes -= entry.bytes;
    }
  }
}
