// CPF and CNPJ checked by their digits, the same rule the server applies.

function checkDigit(digits: number[], weights: number[]): number {
  const rest = weights.reduce((sum, w, i) => sum + w * digits[i], 0) % 11
  return rest < 2 ? 0 : 11 - rest
}

export function isValidDocument(raw: string): boolean {
  const d = raw.replace(/\D/g, '').split('').map(Number)
  if (d.length !== 11 && d.length !== 14) return false
  if (d.every((x) => x === d[0])) return false
  if (d.length === 11) {
    return [9, 10].every((len) => checkDigit(d, Array.from({ length: len }, (_, i) => len + 1 - i)) === d[len])
  }
  const weights = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
  return checkDigit(d, weights.slice(1)) === d[12] && checkDigit(d, weights) === d[13]
}
