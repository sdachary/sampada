// Quick-log calculator — expression parser tests.
// Run: node --test test/calc.test.ts (or via npm test)
//
// The expectations are hand-computed, not copied from the implementation, so a
// parser that breaks arithmetic fails here. Money is rounded to paise.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { evaluateExpression, expressionValue } from '../src/lib/calc.ts';

const value = (expr: string): number | null => {
  const result = evaluateExpression(expr);
  assert.equal(result.ok, true, `expected ${expr} to evaluate`);
  return result.ok ? result.value : null;
};

const reason = (expr: string): string => {
  const result = evaluateExpression(expr);
  assert.equal(result.ok, false, `expected ${expr} to be rejected`);
  return result.ok ? '' : result.reason;
};

test('the ticket example: 499+120 is 619', () => {
  assert.equal(value('499+120'), 619);
});

test('addition and subtraction', () => {
  assert.equal(value('1200-350'), 850);
  assert.equal(value('10+20+30'), 60);
  assert.equal(value('100-20-30'), 50);
});

test('multiplication and division take precedence over addition', () => {
  assert.equal(value('2+3*4'), 14);
  assert.equal(value('100/4+10'), 35);
  assert.equal(value('2*3+4*5'), 26);
});

test('same-precedence operators are left-associative', () => {
  assert.equal(value('100-20-30'), 50);
  assert.equal(value('100/5/2'), 10);
});

test('the unicode operators the keypad uses', () => {
  assert.equal(value('6×7'), 42);
  assert.equal(value('84÷2'), 42);
});

test('decimals', () => {
  assert.equal(value('12.5*2'), 25);
  assert.equal(value('10.50+0.25'), 10.75);
});

test('a unary sign is allowed on a number', () => {
  assert.equal(value('-5+10'), 5);
  assert.equal(value('499+-120'), 379);
});

test('the result is rounded to paise, once, at the end', () => {
  assert.equal(value('0.1+0.2'), 0.3);
  assert.equal(value('100/3*3'), 100);
  assert.equal(value('19.99*3'), 59.97);
});

test('an unfinished expression is not a number', () => {
  assert.equal(reason('499+'), 'invalid');
  assert.equal(reason('*120'), 'invalid');
  assert.equal(reason('499+120+'), 'invalid');
});

test('division by zero is refused, not Infinity', () => {
  assert.equal(reason('100/0'), 'divide-by-zero');
  assert.equal(reason('10/0*5'), 'divide-by-zero');
});

test('junk is rejected rather than half-evaluated', () => {
  assert.equal(reason('499+120abc'), 'invalid');
  assert.equal(reason('499; drop table'), 'invalid');
  assert.equal(reason('4 9 9'), 'invalid');
  assert.equal(reason('alert(1)'), 'invalid');
});

test('an empty expression is empty, not invalid', () => {
  assert.equal(reason(''), 'empty');
  assert.equal(reason('   '), 'empty');
});

test('expressionValue is null unless the expression evaluates', () => {
  assert.equal(expressionValue('499+120'), 619);
  assert.equal(expressionValue('499+'), null);
  assert.equal(expressionValue(''), null);
});
