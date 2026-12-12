// How log lines are coloured and matched: shared by the live log tab and a job's detail panel.

const LEVEL_CLASS = { DEBUG: 'dt-log--debug', INFO: 'dt-log--info', WARN: 'dt-log--warn', ERROR: 'dt-log--error' };
const LEVEL = /\blevel=(DEBUG|INFO|WARN|ERROR)\b/;

/** The desktop's own lines stay green; agent lines take the colour of their slog level. */
export function lineClass(entry) {
  if (entry.stream === 'system') return 'xg-terminal__system';
  const level = LEVEL.exec(entry.line);
  if (level) return LEVEL_CLASS[level[1]];
  return entry.stream === 'stderr' ? 'dt-log--error' : 'dt-log--info';
}

/** The agent's own lines about one attempt (its slog records carry attempt=<id>). */
export function linesOfAttempt(logs, attemptId) {
  const mention = new RegExp(`\\battempt=${Number(attemptId)}\\b`);
  return logs.filter((entry) => mention.test(entry.line));
}
