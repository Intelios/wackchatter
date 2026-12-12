import { type CacheShare, describeCacheShare } from '../lib/cacheShare.ts';
import './cacheReadout.css';

/** One quiet line: how much of the prompts the provider read from its cache. */
export function CacheReadout({
  share,
  overallLabel,
}: {
  share: CacheShare | null;
  overallLabel: string;
}) {
  const { value, title } = describeCacheShare(share, overallLabel);
  return (
    <p className="w3-cache" title={title}>
      <span>Cache</span>
      <b data-empty={share ? undefined : true}>{value}</b>
    </p>
  );
}
