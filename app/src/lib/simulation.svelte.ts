// The runs made since NeWT opened, by plan. Nothing is worked out again until
// Run is pressed, so a run stays when the screen is left and opened again.

import type { SimulationRun } from './bindings.ts';

export const runs = $state<Record<string, SimulationRun>>({});
