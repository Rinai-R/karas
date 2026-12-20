/** Managed launches alone enable idle exit and name the activation fence that keeps updates/rollbacks alive.
 * Dependency-free so the karasd launcher can read it. */
export const KARASD_MANAGED_ACTIVATION_ROOT_ENV = 'KARAS_KARASD_MANAGED_ACTIVATION_ROOT'

/** Host login env naming a machine's own managed-server data on a shared home; clones copy /etc/machine-id. */
export const KARAS_MACHINE_NAME_ENV = 'KARAS_MACHINE_NAME'
