import { expect, test } from 'bun:test';
import { testCloudConnection } from './cloudConnection';

test('checks the entered key with the selected provider and redacts echoed credentials', async () => {
  const requests: unknown[] = [];
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch(req, listener) {
      if (listener.upgrade(req)) return;
      return new Response(null, { status: 400 });
    },
    websocket: {
      message(ws, data) {
        const request = JSON.parse(String(data));
        requests.push(request);
        if (request.apiKey === 'invalid-test-key') {
          ws.send(JSON.stringify({ type: 'error', error: 'Key invalid-test-key rejected.' }));
        } else if (request.type === 'listGoogleModels') {
          const models = request.apiKey === 'empty-test-key' ? [] : [
            { id: 'test-gemini', transport: 'live', kind: 'live' },
          ];
          ws.send(JSON.stringify({ type: 'googleModels', models }));
        } else {
          ws.send(JSON.stringify({ type: 'cloudConnectionOk' }));
        }
      },
    },
  });
  const url = `ws://127.0.0.1:${server.port}`;
  try {
    await testCloudConnection(url, 'soniox', '  soniox-test-key  ', 'ignored-model');
    await testCloudConnection(url, 'elevenlabs', 'elevenlabs-test-key', 'scribe_v3_live');
    await expect(testCloudConnection(url, 'elevenlabs', 'invalid-test-key'))
      .rejects.toThrow('Key [redacted] rejected.');
    await testCloudConnection(url, 'google', '  google-test-key  ');
    await testCloudConnection(url, 'google', 'empty-test-key');
    await expect(testCloudConnection(url, 'google', 'invalid-test-key')).rejects.toThrow('Key [redacted] rejected.');
    await expect(testCloudConnection(url, 'soniox', ' ')).rejects.toThrow('Enter an API key first.');
    expect(requests).toEqual([
      { type: 'testCloudConnection', provider: 'soniox', apiKey: 'soniox-test-key' },
      { type: 'testCloudConnection', provider: 'elevenlabs', apiKey: 'elevenlabs-test-key', elevenLabsModelId: 'scribe_v3_live' },
      { type: 'testCloudConnection', provider: 'elevenlabs', apiKey: 'invalid-test-key' },
      { type: 'listGoogleModels', apiKey: 'google-test-key' },
      { type: 'listGoogleModels', apiKey: 'empty-test-key' },
      { type: 'listGoogleModels', apiKey: 'invalid-test-key' },
    ]);
  } finally {
    await server.stop(true);
  }
});
