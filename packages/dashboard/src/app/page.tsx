'use client';

import React, { useState, useEffect, useCallback } from 'react';
import { NETWORK_PRESETS, PresetId } from './endpoints';
import { PRESET_STORAGE_KEY, resolveInitialPreset } from './preset-resolution';
import { NetworkSelector } from './components/NetworkSelector';
import { ConsensusBanner } from './components/ConsensusBanner';
import { OverviewTab } from './components/OverviewTab';
import { AddressesTab } from './components/AddressesTab';
import { TransactionsTab } from './components/TransactionsTab';
import { FaucetTab } from './components/FaucetTab';
import { SendTab } from './components/SendTab';
import { HealthTab } from './components/HealthTab';
import { ExplorerTab } from './components/ExplorerTab';

export default function Dashboard() {
  const [activePreset, setActivePreset] = useState<PresetId>('regtest-lightwalletd');
  const [presetInitialized, setPresetInitialized] = useState<boolean>(false);
  const [activeTab, setActiveTab] = useState<'overview' | 'addresses' | 'transactions' | 'faucet' | 'send' | 'health' | 'explorer'>('overview');
  const [explorerInitialQuery, setExplorerInitialQuery] = useState<string>('');
  const [accountSource, setAccountSource] = useState<'auto' | 'project' | 'fixture'>('auto');
  const [activeAccountIndex, setActiveAccountIndex] = useState<number>(0);
  const [nodeInfo, setNodeInfo] = useState<any>(null);
  const [accountData, setAccountData] = useState<any>(null);
  const [loading, setLoading] = useState(true);
  const [actionStatus, setActionStatus] = useState<string>('');

  // Send state
  const [sendToAddress, setSendToAddress] = useState<string>('');
  const [sendAmount, setSendAmount] = useState<string>('0.1');
  const [sendMemo, setSendMemo] = useState<string>('');
  const [sendSubmitting, setSendSubmitting] = useState<boolean>(false);
  const [sendReceipt, setSendReceipt] = useState<any>(null);

  const currentPreset = NETWORK_PRESETS[activePreset] || NETWORK_PRESETS['regtest-lightwalletd'];
  const network = currentPreset.network;
  const endpoint = currentPreset.endpoint;

  const refreshData = useCallback(async () => {
    try {
      setLoading(true);
      const [statusRes, acctRes] = await Promise.all([
        fetch(`/api/status?preset=${activePreset}`),
        fetch(`/api/account?preset=${activePreset}&source=${accountSource}&index=${activeAccountIndex}`),
      ]);

      const statusJson = await statusRes.json();
      const acctJson = await acctRes.json();

      if (statusJson.success) {
        setNodeInfo(statusJson.info || statusJson);
      } else if (statusJson.nodeSync) {
        setNodeInfo({
          ...(statusJson.info || {}),
          nodeSync: statusJson.nodeSync,
          syncState: statusJson.nodeSync.syncState,
          syncPercent: statusJson.nodeSync.syncPercent,
          blocks: statusJson.nodeSync.blocks,
          headers: statusJson.nodeSync.headers,
          estimatedHeight: statusJson.nodeSync.estimatedHeight,
        });
      } else {
        setNodeInfo(null);
      }

      if (acctJson) {
        setAccountData(acctJson);
      } else {
        setAccountData(null);
      }
    } catch (e: any) {
      console.error('Error fetching dashboard data:', e);
    } finally {
      setLoading(false);
    }
  }, [activePreset, accountSource, activeAccountIndex]);

  // Load initial preset in order: URL (?preset=) > localStorage > project config (/api/config) > lightwalletd
  useEffect(() => {
    let urlPreset: string | null = null;
    let storagePreset: string | null = null;
    if (typeof window !== 'undefined') {
      const searchParams = new URLSearchParams(window.location.search);
      urlPreset = searchParams.get('preset');
      try {
        storagePreset = window.localStorage.getItem(PRESET_STORAGE_KEY);
      } catch {}
    }

    if (urlPreset || storagePreset) {
      const resolved = resolveInitialPreset({ urlPreset, storagePreset });
      setActivePreset(resolved);
      setPresetInitialized(true);
      return;
    }

    fetch('/api/config')
      .then((res) => res.json())
      .then((data) => {
        const resolved = resolveInitialPreset({
          urlPreset,
          storagePreset,
          projectPreset: data?.config?.preset ?? null,
        });
        setActivePreset(resolved);
      })
      .catch(() => {})
      .finally(() => {
        setPresetInitialized(true);
      });
  }, []);

  const nodeSync = nodeInfo?.nodeSync || nodeInfo;
  const syncState = nodeSync?.syncState || (network === 'regtest' ? 'regtest' : 'unknown');
  const syncPercent = nodeSync?.syncPercent ?? null;

  useEffect(() => {
    if (!presetInitialized) return;
    refreshData();
  }, [presetInitialized, refreshData]);

  useEffect(() => {
    let timeoutId: any = null;
    let cancelled = false;

    const scheduleNext = () => {
      if (cancelled) return;
      if (typeof document !== 'undefined' && document.hidden) {
        return;
      }

      const currentState = nodeInfo?.syncState || nodeInfo?.nodeSync?.syncState;
      let delay = 10000;
      if (currentState === 'syncing') {
        delay = 5000;
      } else if (currentState === 'synced') {
        delay = 30000;
      }

      timeoutId = setTimeout(async () => {
        if (!cancelled && (typeof document === 'undefined' || !document.hidden)) {
          await refreshData();
          scheduleNext();
        }
      }, delay);
    };

    scheduleNext();

    const handleVisibilityChange = () => {
      if (typeof document !== 'undefined' && !document.hidden) {
        refreshData().then(() => {
          scheduleNext();
        });
      } else if (timeoutId) {
        clearTimeout(timeoutId);
      }
    };

    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', handleVisibilityChange);
    }

    return () => {
      cancelled = true;
      if (timeoutId) clearTimeout(timeoutId);
      if (typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', handleVisibilityChange);
      }
    };
  }, [refreshData, nodeInfo?.syncState, nodeInfo?.nodeSync?.syncState]);

  const handleMine = async (blocks = 1) => {
    if (network !== 'regtest') return;
    try {
      setActionStatus(`Mining ${blocks} block(s)...`);
      const res = await fetch('/api/mine', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ blocks, preset: activePreset, endpoint }),
      });
      const data = await res.json();
      if (data.success) {
        setActionStatus(`Mined ${blocks} block(s) successfully!`);
        refreshData();
      } else {
        setActionStatus(`Mining error: ${data.error}`);
      }
    } catch (e: any) {
      setActionStatus(`Mining failed: ${e.message}`);
    }
  };

  const handleFund = async () => {
    if (network !== 'regtest') return;
    if (!accountData?.unifiedAddress) return;

    try {
      setActionStatus('Funding account with 1.0 ZEC...');
      const res = await fetch('/api/fund', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ address: accountData.unifiedAddress, amount: '1.0', endpoint, preset: activePreset }),
      });
      const data = await res.json();
      if (data.success) {
        const statusMsg =
          data.confirmed && data.minedHeight
            ? `Funded! Confirmed in block ${data.minedHeight} (Txid: ${data.txid?.slice(0, 16)}...)`
            : data.minedHeight
              ? `Funded! ${data.reason || `Mined block ${data.minedHeight}, but the indexer has not caught up yet; retry in a few seconds`} (Txid: ${data.txid?.slice(0, 16)}...)`
              : `Funded! Submitted to the mempool: mine a block to confirm (Txid: ${data.txid?.slice(0, 16)}...)`;
        setActionStatus(statusMsg);
        refreshData();
      } else {
        setActionStatus(`Funding error: ${data.error}`);
      }
    } catch (e: any) {
      setActionStatus(`Funding failed: ${e.message}`);
    }
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!sendToAddress) {
      setActionStatus('Please enter a recipient address');
      return;
    }
    setSendSubmitting(true);
    setActionStatus(`Sending ${sendAmount} ZEC to ${sendToAddress.slice(0, 16)}...`);
    try {
      const res = await fetch('/api/fund', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ address: sendToAddress, amount: sendAmount, endpoint, preset: activePreset }),
      });
      const data = await res.json();
      if (data.success) {
        setSendReceipt({
          txid: data.txid,
          amount: data.amount,
          fee: data.fee,
          to: sendToAddress,
          confirmed: Boolean(data.confirmed),
          minedHeight: data.minedHeight ?? null,
          reason: data.reason ?? null,
        });
        const statusMsg =
          data.confirmed && data.minedHeight
            ? `Confirmed in block ${data.minedHeight}! Txid: ${data.txid?.slice(0, 16)}...`
            : data.minedHeight
              ? `${data.reason || `Mined block ${data.minedHeight}, but the indexer has not caught up yet; retry in a few seconds`} Txid: ${data.txid?.slice(0, 16)}...`
              : `Submitted to the mempool: mine a block to confirm. Txid: ${data.txid?.slice(0, 16)}...`;
        setActionStatus(statusMsg);
        refreshData();
      } else {
        setActionStatus(`Send error: ${data.error}`);
      }
    } catch (e: any) {
      setActionStatus(`Send failed: ${e.message}`);
    } finally {
      setSendSubmitting(false);
    }
  };

  return (
    <div className="container" style={{ maxWidth: '1200px', margin: '0 auto', padding: '2rem 1rem' }}>
      {/* Top Header */}
      <header style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: '1.5rem', flexWrap: 'wrap', gap: '1rem' }}>
        <div>
          <h1 style={{ fontSize: '1.75rem', fontWeight: 700, letterSpacing: '-0.02em', display: 'flex', alignItems: 'center', gap: '0.65rem' }}>
            <span style={{ color: 'var(--accent-primary)' }}>🛡️</span> Zcash Dev Dashboard
          </h1>
          <p style={{ fontSize: '0.85rem', color: 'var(--text-secondary)', marginTop: '0.25rem' }}>
            Multi-network inspection, consensus verification, and shielded note analytics
          </p>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '0.75rem', flexWrap: 'wrap' }}>
          {/* Header Sync Status Pill */}
          <div
            id="header-sync-pill"
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: '0.45rem',
              padding: '0.35rem 0.75rem',
              borderRadius: '9999px',
              fontSize: '0.8rem',
              fontWeight: 500,
              background: 'var(--btn-secondary-bg)',
              border: '1px solid var(--border-color)',
            }}
          >
            <span
              id="header-sync-dot"
              style={{
                display: 'inline-block',
                width: '8px',
                height: '8px',
                borderRadius: '50%',
                background:
                  syncState === 'synced'
                    ? 'var(--color-success)'
                    : syncState === 'syncing'
                    ? 'var(--color-warning)'
                    : syncState === 'regtest'
                    ? 'var(--text-secondary)'
                    : 'var(--color-warning)',
              }}
              className={syncState === 'syncing' ? 'pulse' : undefined}
            />
            <span style={{ color: 'var(--text-primary)' }}>
              {syncState === 'synced'
                ? 'synced'
                : syncState === 'syncing'
                ? `syncing ${syncPercent !== null ? `${syncPercent}%` : ''}`.trim()
                : syncState === 'regtest'
                ? 'regtest'
                : 'unknown'}
            </span>
          </div>

          <NetworkSelector
            activePreset={activePreset}
            onSelectPreset={(p) => {
              setActivePreset(p);
              setExplorerInitialQuery('');
              if (typeof window !== 'undefined') {
                try {
                  window.localStorage.setItem(PRESET_STORAGE_KEY, p);
                } catch {}
                const url = new URL(window.location.href);
                url.searchParams.set('preset', p);
                window.history.replaceState(null, '', url.toString());
              }
            }}
            isConnected={Boolean(nodeInfo)}
            endpoint={endpoint}
          />
        </div>
      </header>

      {/* Consensus Verification Banner */}
      <ConsensusBanner nodeInfo={nodeInfo} network={network} />

      {/* Navigation Tabs */}
      <nav style={{ display: 'flex', gap: '0.5rem', borderBottom: '1px solid var(--border-color)', marginBottom: '1.5rem', paddingBottom: '0.5rem', overflowX: 'auto' }}>
        {[
          { id: 'overview', label: 'Overview' },
          { id: 'addresses', aliasId: 'keys', label: 'Keys' },
          { id: 'transactions', aliasId: 'activity', label: 'Activity' },
          { id: 'faucet', label: 'Faucet / Mine' },
          { id: 'send', label: 'Send' },
          { id: 'health', label: 'Health' },
          { id: 'explorer', label: 'Explorer' },
        ].map(({ id, aliasId, label }) => (
          <React.Fragment key={id}>
            <button
              id={`tab-${id}`}
              data-testid={`tab-${id}`}
              className={activeTab === id ? 'btn-primary' : 'btn-secondary'}
              style={{ fontSize: '0.85rem', padding: '0.45rem 1rem' }}
              onClick={() => setActiveTab(id as any)}
            >
              {label}
            </button>
            {aliasId && (
              <button
                id={`tab-${aliasId}`}
                data-testid={`tab-${aliasId}`}
                style={{ display: 'none' }}
                onClick={() => setActiveTab(id as any)}
              />
            )}
          </React.Fragment>
        ))}
      </nav>

      {/* Tab Panels */}
      <main>
        {activeTab === 'overview' && (
          <OverviewTab
            accountData={accountData}
            nodeInfo={nodeInfo}
            preset={activePreset}
            network={network}
            onMine={handleMine}
            onFund={handleFund}
            actionStatus={actionStatus}
          />
        )}

        {activeTab === 'addresses' && (
          <AddressesTab
            accountData={accountData}
            activeAccountIndex={activeAccountIndex}
            onSelectAccountIndex={(idx) => {
              setAccountSource('fixture');
              setActiveAccountIndex(idx);
            }}
            onSelectAccount={(source, idx) => {
              setAccountSource(source);
              setActiveAccountIndex(idx);
            }}
            network={network}
            onRefresh={refreshData}
          />
        )}

        {activeTab === 'transactions' && (
          <TransactionsTab
            notes={accountData?.notes || []}
            network={network}
            preset={activePreset}
            account="account0"
            onNavigateTx={(txid) => {
              setExplorerInitialQuery(txid);
              setActiveTab('explorer');
            }}
          />
        )}

        {activeTab === 'faucet' && (
          <FaucetTab
            preset={activePreset}
            network={network}
            accountData={accountData}
            onMine={handleMine}
            onFund={handleFund}
            actionStatus={actionStatus}
          />
        )}

        {activeTab === 'send' && (
          <SendTab
            preset={activePreset}
            network={network}
            sendToAddress={sendToAddress}
            setSendToAddress={setSendToAddress}
            sendAmount={sendAmount}
            setSendAmount={setSendAmount}
            sendMemo={sendMemo}
            setSendMemo={setSendMemo}
            sendSubmitting={sendSubmitting}
            sendReceipt={sendReceipt}
            actionStatus={actionStatus}
            onSend={handleSend}
          />
        )}

        {activeTab === 'health' && (
          <HealthTab
            preset={activePreset}
            nodeInfo={nodeInfo}
            isConnected={Boolean(nodeInfo)}
            endpoint={endpoint}
          />
        )}

        {activeTab === 'explorer' && (
          <ExplorerTab
            preset={activePreset}
            network={network}
            initialQuery={explorerInitialQuery}
            onNavigateTx={(txid) => {
              setExplorerInitialQuery(txid);
              setActiveTab('explorer');
            }}
          />
        )}
      </main>
    </div>
  );
}
