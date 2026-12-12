# Rational with two string arguments gives a wrong value

Labels:

## Description

`Rational('0.5', '100')` returns `1/100100`, while `Rational(0.5, 100)` correctly returns `1/200`. Older sympy (1.8) returned the right value. Reproduction:

```python
from sympy import Rational
Rational('0.5', '100')   # 1/100100, expected 1/200
Rational(0.5, 100)       # 1/200
```

## Acceptance criteria

- `Rational('0.5', '100')` equals `Rational(1, 200)`.
- Numerator and denominator given as strings (decimals, integers, fractions) give the same value as the same numbers given as numbers.
- Calls with a single argument or with two numeric arguments behave as before.
