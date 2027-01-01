export type AccountSource = 'project' | 'fixture';

export interface AccountOption {
  id: string;
  source: AccountSource;
  index: number;
  label: string;
}

export interface RegtestAccountSelection {
  source: AccountSource;
  index: number;
  label: string;
  hasProjectAccount: boolean;
  availableAccounts: AccountOption[];
}

export function resolveRegtestAccountSelection(opts: {
  requestedSource?: string | null;
  requestedIndex?: number;
  hasProjectMnemonic: boolean;
  projectAccountIndex?: number;
  projectNetwork?: string | null;
}): RegtestAccountSelection {
  const fixtureIndex = Number.isInteger(opts.requestedIndex) && (opts.requestedIndex as number) >= 0
    ? (opts.requestedIndex as number)
    : 0;
  const projectIndex = Number.isInteger(opts.projectAccountIndex) && (opts.projectAccountIndex as number) >= 0
    ? (opts.projectAccountIndex as number)
    : 0;
  const projectNet = (opts.projectNetwork || 'regtest').trim().toLowerCase();
  const allowProjectAccount = opts.hasProjectMnemonic && projectNet === 'regtest';

  const availableAccounts: AccountOption[] = [];
  if (allowProjectAccount) {
    availableAccounts.push({
      id: 'project',
      source: 'project',
      index: projectIndex,
      label: 'App account (.env.local)',
    });
  }
  for (const idx of [0, 1, 2]) {
    availableAccounts.push({
      id: `fixture-${idx}`,
      source: 'fixture',
      index: idx,
      label: `Fixture account ${idx} (public test key)`,
    });
  }

  const req = (opts.requestedSource || 'auto').trim().toLowerCase();
  const useProject = allowProjectAccount && (req === 'project' || req === 'auto');

  if (useProject) {
    return {
      source: 'project',
      index: projectIndex,
      label: 'App account (.env.local)',
      hasProjectAccount: true,
      availableAccounts,
    };
  }

  return {
    source: 'fixture',
    index: fixtureIndex,
    label: `Fixture account ${fixtureIndex} (public test key)`,
    hasProjectAccount: allowProjectAccount,
    availableAccounts,
  };
}
