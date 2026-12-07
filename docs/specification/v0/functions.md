# Functions

::: warning Draft
This version may still change before it is published.
:::

The verifier adds these functions to CEL. None of them knows a domain, reads a clock or reaches a network.

| Function                    | Gives                                                                                                  |
| --------------------------- | ------------------------------------------------------------------------------------------------------ |
| `index_of(list, value)`     | The position of the first item equal to `value`, or `-1`.                                             |
| `list_of(value)`            | A list as it is, `null` as an empty list, anything else as a list of one.                              |
| `pick(map, names)`          | The fields of `map` whose names are in the list `names`.                                              |
| `texts(value)`              | Every text inside a value, however deep: list items in order, map fields in the order of their names. |
| `find_all(text, pattern)`   | Every match of a regular expression in a text, or in each text of a list: its first group, or the whole match. |
| `is_datetime(text)`         | Whether a text is a date and time with its offset, as in RFC 3339, seconds optional.                  |
| `is_duration(text)`         | Whether a text is an ISO 8601 duration in weeks, or in days, hours, minutes and seconds, above zero.  |
| `instant(text)`             | The moment a date and time names, in whole seconds since 1970-01-01T00:00:00Z.                        |
| `sum(list)`                 | The sum of a list of numbers: an `int` when every item is one, a `double` otherwise.                  |
| `parses_cel(text)`          | Whether a text is a CEL expression that compiles.                                                     |

`is_datetime` and `is_duration` give `false` for anything that is not a text. `index_of`, `pick`, `find_all`,
`instant` and `sum` fail on arguments of the wrong kind, and `sum` fails when a sum of `int` overflows. Regular
expressions follow the syntax of the Rust `regex` crate, which has no backreferences and runs in linear time.

## Dates, times and durations

A date and time is `YYYY-MM-DDTHH:MM`, then optionally `:SS` and a fraction, then `Z` or an offset `+HH:MM` or
`-HH:MM`. The date MUST exist in the Gregorian calendar, the hour MUST be 0 to 23, minutes and seconds 0 to 59, and an
offset at most 23:59.

A duration is `P` followed by weeks (`P2W`), or by days and a time part (`P1DT2H30M`). It MUST NOT end with `T` and at
least one of its numbers MUST be above zero.

Money SHOULD be written in whole cents, so that `sum` stays exact.
