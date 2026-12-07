export function maxBytes(limit: number) {
  return (value: string): boolean =>
    new TextEncoder().encode(value).length <= limit;
}
