// Rebalance v2 — React hook for rebalance functionality

import { useState, useCallback, useEffect } from 'react';
import { useAuth } from '../../lib/useAuth';
import { api } from '../../lib/api';
import { rebalanceV2, rebalanceV1, portfolioToHoldings, apiConfigToEngineConfig, engineConfigToApiConfig } from '../rebalance/index.ts';

interface UseRebalanceOptions {
  portfolioId: string;
  autoLoad?: boolean;
}

export function useRebalance({ portfolioId, autoLoad = true }: UseRebalanceOptions) {
  const { /* user */ } = useAuth();

  const [holdings, setHoldings] = useState<any[]>([]);
  const [config, setConfig] = useState<any>(null);
  const [result, setResult] = useState<any>(null);
  const [v1Result, setV1Result] = useState<any>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadData = useCallback(async () => {
    if (!portfolioId) return;
    setLoading(true);
    setError(null);
    try {
      // Load portfolio with rebalance config
      const portfolio = await api.request(`/api/v1/portfolios/${portfolioId}`);
      setHoldings(portfolio.investments || []);
      setConfig(portfolio.rebalance_config || null);
    } catch (err) {
      setError(err.message);
    } finally {
      setLoading(false);
    }
  }, [portfolioId]);

  useEffect(() => {
    if (autoLoad) loadData();
  }, [loadData, autoLoad]);

  const runRebalance = useCallback(async (customContribution?: number) => {
    if (!portfolioId) return;
    setLoading(true);
    setError(null);
    try {
      const contribution = customContribution || (config?.contribution || 21000);
      // Frontend engine execution
      const portfolio = await api.request(`/api/v1/portfolios/${portfolioId}`);
      const holdings = portfolioToHoldings(portfolio);
      const engineConfig = { ...apiConfigToEngineConfig(config || {}), contribution };

      const result = rebalanceV2(holdings, engineConfig);
      setResult(result);

      // Also run v1 for comparison
      const v1Result = rebalanceV1(holdings, { contribution: engineConfig.contribution });
      setV1Result(v1Result);
    } catch (err) {
      setError(err.message);
    } finally {
      setLoading(false);
    }
  }, [config, portfolioId]);

  const saveConfig = async (newConfig: any) => {
    // The worker stores snake_case; the engine speaks camelCase.
    const updated = await api.updateRebalanceConfig(portfolioId, engineConfigToApiConfig(newConfig));
    setConfig(updated);
  };

  return {
    holdings,
    config,
    result,
    v1Result,
    loading,
    error,
    loadData,
    runRebalance,
    saveConfig,
  };
}

export default useRebalance;
