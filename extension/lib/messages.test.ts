import { describe, expect, test } from 'bun:test';
import {
  DEFAULT_SERVER_PORT,
  DEFAULT_SUBTITLE_STYLE,
  SPEAKER_COLORS,
  formatRunnerBackendLabel,
  getSpeakerColor,
  hexToRgba,
  parsePortFromServerUrl,
  portToServerUrl,
  pruneExpiredSubtitleLines,
  pushSubtitleLine,
  resolveEffectiveTranslatorEngine,
  sanitizeDiarizationModel,
  sanitizeEndpointMechanism,
  sanitizePort,
  sanitizeProvider,
  sanitizeRunnerBackend,
  sanitizeSubtitleStyle,
  sanitizeTranslatorEngine,
  sanitizeVadModel,
} from './messages';

describe('subtitle style helpers', () => {
  test('sanitizes defaults, bounds, and invalid hex colors', () => {
    expect(sanitizeSubtitleStyle()).toEqual(DEFAULT_SUBTITLE_STYLE);
    expect(
      sanitizeSubtitleStyle({
        fontSize: 99,
        bgOpacity: -10,
        textColor: 'red',
        bgColor: '#1a2b3c',
        maxLines: 99,
        lineExpireSec: 0,
      }),
    ).toEqual({
      fontSize: 56,
      bgOpacity: 0,
      textColor: '#ffffff',
      bgColor: '#1a2b3c',
      maxLines: 5,
      lineExpireSec: 1,
    });
    expect(
      sanitizeSubtitleStyle({
        maxLines: 0,
        lineExpireSec: 99,
      }),
    ).toMatchObject({
      maxLines: 1,
      lineExpireSec: 15,
    });
  });

  test('converts hex color + opacity percentage into rgba()', () => {
    expect(hexToRgba('#000000', 78)).toBe('rgba(0, 0, 0, 0.78)');
    expect(hexToRgba('#3b82f6', 100)).toBe('rgba(59, 130, 246, 1)');
    expect(hexToRgba('#ffffff', 0)).toBe('rgba(255, 255, 255, 0)');
  });

  test('maps speaker IDs deterministically to high-contrast colors', () => {
    expect(getSpeakerColor(1)).toBe(SPEAKER_COLORS[0]);
    expect(getSpeakerColor(2)).toBe(SPEAKER_COLORS[1]);
    expect(getSpeakerColor(9)).toBe(SPEAKER_COLORS[0]);
    expect(getSpeakerColor(0)).toBe(SPEAKER_COLORS[0]);
  });

  test('sanitizes and formats custom server ports safely', () => {
    expect(sanitizePort(1)).toBe(1);
    expect(sanitizePort(8765)).toBe(8765);
    expect(sanitizePort(65535)).toBe(65535);
    expect(sanitizePort(' 9000 ')).toBe(9000);
    expect(sanitizePort(0)).toBeNull();
    expect(sanitizePort(65536)).toBeNull();
    expect(sanitizePort(-5)).toBeNull();
    expect(sanitizePort('8765.5')).toBeNull();
    expect(sanitizePort('abc')).toBeNull();
    expect(sanitizePort('')).toBeNull();

    expect(portToServerUrl(9123)).toBe('ws://127.0.0.1:9123');
    expect(portToServerUrl(0)).toBe(`ws://127.0.0.1:${DEFAULT_SERVER_PORT}`);
    expect(parsePortFromServerUrl('ws://127.0.0.1:9123')).toBe(9123);
    expect(parsePortFromServerUrl('not-a-url')).toBe(DEFAULT_SERVER_PORT);
    expect(parsePortFromServerUrl('ws://127.0.0.1')).toBe(DEFAULT_SERVER_PORT);
  });

  test('manages stacked multi-line interim updates, caps, and expiry cleanly', () => {
    const first = pushSubtitleLine(
      [],
      { text: 'こんにちは', speakers: [1], isFinal: false, updatedAt: 1000 },
      1,
    );
    expect(first.nextId).toBe(2);
    expect(first.lines).toHaveLength(1);
    expect(first.lines[0]?.id).toBe(1);

    // Subsequent interim and final replace trailing interim keeping id=1
    const final1 = pushSubtitleLine(
      first.lines,
      { text: 'こんにちは！', speakers: [1], isFinal: true, updatedAt: 1500 },
      first.nextId,
    );
    expect(final1.nextId).toBe(2);
    expect(final1.lines).toHaveLength(1);
    expect(final1.lines[0]).toMatchObject({ id: 1, text: 'こんにちは！', isFinal: true });

    // Second speaker after final appends a stacked line with new id=2
    const second = pushSubtitleLine(
      final1.lines,
      { text: 'おはよう', speakers: [2], isFinal: true, updatedAt: 2000 },
      final1.nextId,
    );
    expect(second.lines).toHaveLength(2);
    expect(second.lines.map((l) => l.id)).toEqual([1, 2]);

    // Capped at maxLines=3
    const third = pushSubtitleLine(
      second.lines,
      { text: '三行目', speakers: [1, 2], isFinal: true, updatedAt: 2500 },
      second.nextId,
    );
    const fourth = pushSubtitleLine(
      third.lines,
      { text: '四行目', speakers: [1], isFinal: true, updatedAt: 3000 },
      third.nextId,
    );
    expect(fourth.lines.map((l) => l.id)).toEqual([2, 3, 4]);

    // Stale finalized lines older than expireMs=8000 are pruned
    const afterPause = pushSubtitleLine(
      fourth.lines,
      { text: '久しぶり', speakers: [2], isFinal: true, updatedAt: 15000 },
      fourth.nextId,
    );
    expect(afterPause.lines.map((l) => l.text)).toEqual(['久しぶり']);
  });

  test('sanitizes provider kind and translator engine safely', () => {
    expect(sanitizeProvider('google')).toBe('google');
    expect(sanitizeProvider('soniox')).toBe('soniox');
    expect(sanitizeProvider('elevenlabs')).toBe('elevenlabs');
    expect(sanitizeProvider('local')).toBe('local');
    expect(sanitizeProvider('unknown')).toBe('local');
    expect(sanitizeProvider(undefined)).toBe('local');

    expect(sanitizeTranslatorEngine('hy-mt3')).toBe('hy-mt3');
    expect(sanitizeTranslatorEngine('asr')).toBe('asr');
    expect(sanitizeTranslatorEngine('disabled')).toBe('disabled');
    expect(sanitizeTranslatorEngine('gemini')).toBe('disabled');
    expect(sanitizeTranslatorEngine(undefined)).toBe('disabled');

    expect(
      resolveEffectiveTranslatorEngine('disabled', { supportsDirectS2tt: true }),
    ).toBe('disabled');
    expect(
      resolveEffectiveTranslatorEngine('asr', { supportsDirectS2tt: true }),
    ).toBe('asr');
    expect(
      resolveEffectiveTranslatorEngine('hy-mt3', { supportsDirectS2tt: true }),
    ).toBe('hy-mt3');
    expect(
      resolveEffectiveTranslatorEngine('asr', { supportsDirectS2tt: false }),
    ).toBe('disabled');
    expect(
      resolveEffectiveTranslatorEngine('hy-mt3', { supportsDirectS2tt: false }),
    ).toBe('hy-mt3');
    expect(
      resolveEffectiveTranslatorEngine('disabled', {
        supportsDirectS2tt: true,
        translateOnly: true,
      }),
    ).toBe('asr');
    expect(
      resolveEffectiveTranslatorEngine('hy-mt3', {
        supportsDirectS2tt: true,
        translateOnly: true,
      }),
    ).toBe('asr');

    expect(sanitizeVadModel('rms')).toBe('rms');
    expect(sanitizeVadModel('silero-v5')).toBe('silero-v5');
    expect(sanitizeVadModel('bad')).toBe('silero-v5');

    expect(sanitizeEndpointMechanism('silence-fast')).toBe('silence-fast');
    expect(sanitizeEndpointMechanism('fixed-window')).toBe('fixed-window');
    expect(sanitizeEndpointMechanism('other')).toBe('silence-balanced');

    expect(sanitizeDiarizationModel(undefined, true)).toBe('nemotron-sortformer');
    expect(sanitizeDiarizationModel(undefined, false)).toBe('disabled');
    expect(sanitizeDiarizationModel('disabled', true)).toBe('disabled');
    expect(sanitizeDiarizationModel('nemotron-sortformer', false)).toBe('nemotron-sortformer');

    expect(sanitizeRunnerBackend('vulkan')).toBe('vulkan');
    expect(sanitizeRunnerBackend('cuda')).toBe('cuda');
    expect(sanitizeRunnerBackend('metal')).toBe('metal');
    expect(sanitizeRunnerBackend('cpu')).toBe('cpu');
    expect(sanitizeRunnerBackend('invalid')).toBe('auto');
    expect(sanitizeRunnerBackend(undefined)).toBe('auto');

    expect(formatRunnerBackendLabel('auto')).toBe('Auto');
    expect(formatRunnerBackendLabel('cuda')).toBe('CUDA');
    expect(formatRunnerBackendLabel('vulkan')).toBe('Vulkan');
    expect(formatRunnerBackendLabel('metal')).toBe('Metal');
    expect(formatRunnerBackendLabel('cpu')).toBe('CPU');
  });

  test('drops a retracted interim while retaining finalized subtitle lines', () => {
    const finalized = { id: 1, text: 'Hello', isFinal: true, updatedAt: 1000 };
    const interim = { id: 2, text: 'Wo', isFinal: false, updatedAt: 1250 };
    expect(pushSubtitleLine(
      [finalized, interim],
      { text: '', isFinal: false, updatedAt: 1500 },
      3,
    )).toEqual({ lines: [finalized], nextId: 3 });
  });

  test('prunes expired finalized rows while keeping newer finalized and interim rows', () => {
    const oldFinal = { id: 1, text: 'Old', isFinal: true, updatedAt: 1000 };
    const recentFinal = { id: 2, text: 'Recent', isFinal: true, updatedAt: 3500 };
    const activeInterim = { id: 3, text: 'Live', isFinal: false, updatedAt: 1000 };

    expect(
      pruneExpiredSubtitleLines([oldFinal, recentFinal, activeInterim], 5000, 4000),
    ).toEqual([recentFinal, activeInterim]);

    expect(
      pruneExpiredSubtitleLines([oldFinal, recentFinal, activeInterim], 4500, 4000, 2),
    ).toEqual([recentFinal, activeInterim]);
  });
});
