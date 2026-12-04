// A tiny arithmetic parser for the quick-log calculator.
//
// No `eval`, no `Function`: the expression is a string the user typed (or
// built with the keypad), so it is parsed by hand and every character that is
// not a digit, a decimal point or one of the four operators is rejected.
//
// Grammar (standard precedence, left-associative):
//   sum    := term (('+' | '-') term)*
//   term   := number (('*' | '×' | '/' | '÷') number)*
//   number := ['+' | '-'] digits ['.' digits]
//
// Money semantics: the result is rounded to paise (2 dp) once, at the end, so
// intermediate division does not lose a paisa (100/3*3 stays 100, not 99.99).

export type CalcResult =
  | { ok: true; value: number }
  | { ok: false; reason: 'empty' | 'invalid' | 'divide-by-zero' };

const isDigit = (ch: string): boolean => ch >= '0' && ch <= '9';

export function evaluateExpression(input: string): CalcResult {
  const expr = input.trim();
  if (!expr) return { ok: false, reason: 'empty' };

  let i = 0;

  const skipSpaces = (): void => {
    while (i < expr.length && /\s/.test(expr[i])) i += 1;
  };

  const peek = (): string => {
    skipSpaces();
    return expr[i] ?? '';
  };

  function parseNumber(): number | null {
    skipSpaces();
    const start = i;
    if (expr[i] === '+' || expr[i] === '-') i += 1;
    let digits = 0;
    let dots = 0;
    while (i < expr.length) {
      const ch = expr[i];
      if (isDigit(ch)) {
        digits += 1;
        i += 1;
      } else if (ch === '.' && dots === 0) {
        dots += 1;
        i += 1;
      } else {
        break;
      }
    }
    if (digits === 0) {
      i = start;
      return null;
    }
    const value = Number(expr.slice(start, i));
    return Number.isFinite(value) ? value : null;
  }

  function parseTerm(): number | null {
    let left = parseNumber();
    if (left === null) return null;
    for (;;) {
      const op = peek();
      if (op !== '*' && op !== '×' && op !== '/' && op !== '÷') return left;
      i += 1;
      const right = parseNumber();
      if (right === null) return null;
      if ((op === '/' || op === '÷') && right === 0) {
        // Mark it as a division by zero rather than a malformed expression.
        throw new Error('divide-by-zero');
      }
      left = op === '*' || op === '×' ? left * right : left / right;
    }
  }

  function parseSum(): number | null {
    let left = parseTerm();
    if (left === null) return null;
    for (;;) {
      const op = peek();
      if (op !== '+' && op !== '-') return left;
      i += 1;
      const right = parseTerm();
      if (right === null) return null;
      left = op === '+' ? left + right : left - right;
    }
  }

  try {
    const value = parseSum();
    if (value === null) return { ok: false, reason: 'invalid' };
    skipSpaces();
    if (i !== expr.length) return { ok: false, reason: 'invalid' };
    const rounded = Math.round(value * 100) / 100;
    if (!Number.isFinite(rounded)) return { ok: false, reason: 'invalid' };
    return { ok: true, value: rounded };
  } catch (error) {
    if (error instanceof Error && error.message === 'divide-by-zero') {
      return { ok: false, reason: 'divide-by-zero' };
    }
    throw error;
  }
}

/** The amount to write into the form, or null when the expression is not ready yet. */
export function expressionValue(input: string): number | null {
  const result = evaluateExpression(input);
  return result.ok ? result.value : null;
}
