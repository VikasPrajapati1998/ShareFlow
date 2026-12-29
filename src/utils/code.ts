/** Number of digits in a share code. */
export const CODE_LENGTH = 6;

/** Keeps only the digits of typed or pasted input, at most six. */
export function sanitizeCode(input: string): string {
  return input.normalize("NFKC").replace(/[^0-9]/g, "").slice(0, CODE_LENGTH);
}
