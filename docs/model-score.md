# Model-choice score

Question: for a kind of task, which model is the best choice? A model that is right more often is not better if it costs ten times more, and a cheap model that fails is not a saving. `modelscore.py` turns measured runs into one comparable score and a Pareto front, per task type.

## Inputs

One JSON line per run: `model`, `type` (language, tier or role), `task`, `pass`, `tokens`, `seconds`. Use at least 3 runs per task and model (pass^k needs repeats). Cost is in tokens, the unit the harness measures. Real prices change, so they are an input and not a constant: pass `--prices prices.json` (`{"sonnet": {"usd_per_mtok": 6.0}}`, blended input and output) to get USD. Check current prices before filling that file.

## Measures per (model, type)

| Measure | Definition | Why |
| --- | --- | --- |
| pass rate | passes over runs, with a Wilson 95% interval | at 12 runs the interval is about 25 points wide: say so |
| stability | share of tasks where every run passes (pass^k) | a model that works on average is not one you can leave alone |
| cost per success | mean cost of a run divided by the pass rate | the cost of getting one working result, retries included |
| seconds per success | mean wall time divided by the pass rate | same logic for waiting time |
| quality per price | pass rate divided by cost per success | a ranking by value |
| Pareto | no other model is both cheaper per success and at least as often right | the models worth considering at all |

## Score 0 to 10

`score = (40 * pass + 20 * stability + 25 * cost + 15 * speed) / 10`, where cost and speed are 0 to 10 on log scales over cost per success (60k tokens or less is 10, 400k or more is 0) and seconds per success (30 s is 10, 600 s is 0). Success and stability carry 60 percent because wrong output is the expensive case. Anchors are in `modelscore.py`: change them for all models at once.

Do not rank two models whose pass-rate intervals overlap widely on the score alone: look at the Pareto column, then add runs.

## Choice rule

Take the cheapest model on the Pareto front whose pass rate is within a margin (for example 10 points) of the best. Escalate to the next model on failure only if a cheap signal (a failing visible check, a blocking review) predicts the failure; the cascade must be measured end to end like any other method (see RouteLLM's PGR and CPT in [notes/widening.md](../notes/widening.md)).

## Status

`results/model-sample/runs.jsonl` is mock data shaped like a first measurement (coder pass counts of 12/12, 9/12 and 8/12 for three model sizes, illustrative tokens and seconds, rows split arbitrarily between two types). It exists to test the tool, not to rank models. Real data comes from `./bench score` runs recorded with a `model` field.
