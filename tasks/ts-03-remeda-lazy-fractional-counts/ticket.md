# take, drop and flat give different results inside pipe for fractional or NaN counts

Labels:

## Description

Remeda functions can be called data-first (`take(data, n)`) or data-last inside `pipe` (`pipe(data, take(n))`). Both styles are documented as equivalent, but they disagree when the count (or depth, for `flat`) is not a whole number.

The data-first calls go through native `Array.prototype.slice` / `Array.prototype.flat`, which truncate the number toward zero and read `NaN` as 0. Inside `pipe`, the functions run through their lazy (item by item) implementation, which behaves differently:

```ts
take([1, 2, 3, 4, 5], 2.5);           // [1, 2]
pipe([1, 2, 3, 4, 5], take(2.5));     // [1, 2, 3]       (one item too many)
pipe([1, 2, 3, 4, 5], take(NaN));     // [1, 2, 3, 4, 5] (never stops)
pipe([1, 2, 3, 4, 5], drop(2.5));     // [4, 5]          (data-first gives [3, 4, 5])
pipe([[1]], flat(0.5));               // [1]             (data-first gives [[1]])
```

The same happens when the step is fused with earlier lazy steps, e.g. `pipe(data, map(fn), take(2.5))`, and there `take` also calls the upstream mapper more times than the number of items it keeps.

Separately, the type of `flat` accepts a fractional depth literal such as `flat(0.5)` and types the result as if it flattened one level, while at runtime it flattens nothing.

## Acceptance criteria

- For any count `n` (fractions, `NaN`, `0`, `-0`, negative numbers, `Infinity`), `pipe(data, take(n))` and `pipe(data, drop(n))` return the same result as `take(data, n)` and `drop(data, n)`, alone or fused after other lazy steps.
- In a lazy pipeline, `take(n)` stops pulling items from upstream as soon as it has the items it keeps (`map(fn), take(2.5)` calls `fn` twice).
- `pipe(data, flat(depth))` returns the same result as `flat(data, depth)` for fractional depths.
- `flat` only accepts integer depth literals in its types, data-first and data-last; a fractional literal such as `0.5` is a type error.
- Results of data-first calls and of whole-number counts are unchanged.
