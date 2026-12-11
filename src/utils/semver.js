/** "v1.2.3" / "xgpu-agent 1.2.3" -> [1, 2, 3] (null when there is no version in it). */
export function parseSemver(raw) {
  if (!raw) return null;
  const match = String(raw).match(/(\d+)\.(\d+)\.(\d+)/);
  return match ? [Number(match[1]), Number(match[2]), Number(match[3])] : null;
}

/** True when `latest` is a newer version than `current`. */
export function isNewerSemver(current, latest) {
  const cur = parseSemver(current);
  const lat = parseSemver(latest);
  if (!cur || !lat) return false;
  for (let i = 0; i < 3; i += 1) {
    if (lat[i] !== cur[i]) return lat[i] > cur[i];
  }
  return false;
}
