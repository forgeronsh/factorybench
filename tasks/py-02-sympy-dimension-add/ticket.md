# _collect_factor_and_dimension does not detect equivalent dimensions in addition

Labels:

## Description

In the SI unit system, adding quantities whose dimensions are different spellings of the same dimension raises `ValueError`:

```python
from sympy.physics import units
from sympy.physics.units.systems.si import SI
v1 = units.Quantity('v1'); SI.set_quantity_dimension(v1, units.velocity)
SI.set_quantity_scale_factor(v1, 2 * units.meter / units.second)
a1 = units.Quantity('a1'); SI.set_quantity_dimension(a1, units.acceleration)
SI.set_quantity_scale_factor(a1, -9.8 * units.meter / units.second**2)
t1 = units.Quantity('t1'); SI.set_quantity_dimension(t1, units.time)
SI.set_quantity_scale_factor(t1, 5 * units.second)
SI._collect_factor_and_dimension(a1*t1 + v1)
# ValueError: Dimension of "v1" is Dimension(velocity), but it should be Dimension(acceleration*time)
```

acceleration*time and velocity are the same dimension, so the sum is valid.

## Acceptance criteria

- The example above returns a factor and a dimension instead of raising.
- Adding terms whose dimensions are genuinely different still raises `ValueError`.
- Existing behaviour for products, powers and functions is unchanged.
