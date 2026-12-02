import { fetchGoogleModelsViaServer } from './gemini';
import type { CloudProvider } from './messages';

export async function testCloudConnection(
  serverUrl: string,
  provider: CloudProvider,
  apiKey: string,
  elevenLabsModelId?: string,
): Promise<void> {
  const key = apiKey.trim();
  if (!key) throw new Error('Enter an API key first.');

  try {
    if (provider === 'google') {
      await fetchGoogleModelsViaServer(serverUrl, key);
      return;
    }

    await new Promise<void>((resolve, reject) => {
      const socket = new WebSocket(serverUrl);
      const finish = (error?: Error) => {
        clearTimeout(timer);
        socket.onopen = null;
        socket.onmessage = null;
        socket.onerror = null;
        socket.onclose = null;
        if (socket.readyState < WebSocket.CLOSING) socket.close();
        if (error) reject(error);
        else resolve();
      };
      const timer = setTimeout(() => {
        finish(new Error('Timed out testing the provider connection.'));
      }, 15000);

      socket.onopen = () => socket.send(JSON.stringify({
        type: 'testCloudConnection',
        provider,
        apiKey: key,
        elevenLabsModelId: provider === 'elevenlabs' ? elevenLabsModelId || undefined : undefined,
      }));
      socket.onmessage = ({ data }) => {
        try {
          const response = JSON.parse(String(data));
          if (response?.type === 'cloudConnectionOk') {
            finish();
          } else if (response?.type === 'error') {
            finish(new Error(typeof response.error === 'string' ? response.error : 'Provider connection failed.'));
          }
        } catch {
          // Ignore malformed frames.
        }
      };
      socket.onerror = () => finish(new Error('Could not connect to the native server.'));
      socket.onclose = () => finish(new Error('The native server closed the connection before the test finished.'));
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Provider connection failed.';
    throw new Error(message.replaceAll(key, '[redacted]'));
  }
}
