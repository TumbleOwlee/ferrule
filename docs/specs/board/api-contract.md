# Board — API contract

## Commands

- `ferrule board log <card> <event> [<arg>…] [-- <text>]` — every argument after the first `--` is the line's free text (BO-R-009)
- `ferrule board vocab [--event <name>] [--kind <stage|run>]` — `parent` is an alias of `run`. The scope column says `stage`, `run` or `both` (BO-R-032, BO-E-019)
- `ferrule board dump [--run <slug>] [--state <s>…] [--archived]` — read-only JSON dump of the board, printed compact on one line whatever `--format` says (BO-R-011, BO-R-019, BO-R-020, BO-R-023, BO-R-025)

## Stdout

- `card-log=reject reason=<r> event=<e> [<field>=<v>…] hint=<fix>` — the line is not appended. Exit 2. `reason=length` for a line over 160 characters (BO-R-008, BO-R-010)
- `card-new=reject reason=key key=<k> hint=<fields>` and `card-set=reject reason=key key=<k> hint=<fields>` — the card's kind does not take the field, the hint lists the ones it takes, exit 2 (BO-R-030, BO-R-031)
- the dump document: `version`, `runs[]` with `slug`, `card` (`id`, `state`, `fields`), `stages[]` (`id`, `stage`, `state`, `fields`), `events[]` (`card`, `at`, `name`, `value`, `args`, `positional`, `text`), `waiting` (`kind`, `gate`, `at`, `files`) and `archived` (`at`, `abandoned`). Times as stored, `YYYY-MM-DDTHH:MM` UTC (BO-R-011..BO-R-017, BO-R-022, BO-R-024, BO-R-026)

## Stderr

- `ferrule=dev-copy copy=<path> shared=<n> schema=<m>` — printed when a dev build takes its copy. The exit code is unchanged (BO-R-007)
- `ferrule: the log refused its own line: <event and reason>` — a log line of ferrule's own that the board rejects, exit 4 (BO-R-029)
