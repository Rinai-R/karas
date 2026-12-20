/** Set by `karas serve` on its karasd child: '1' when a service manager supervises it, '' otherwise. */
export const KARAS_SERVE_SUPERVISED_ENV = 'KARAS_SERVE_SUPERVISED'

/** EX_TEMPFAIL: a supervised karasd had no terminal daemon, so its terminals would die on restart. */
export const KARASD_EXIT_TERMINALS_NOT_DURABLE = 75
