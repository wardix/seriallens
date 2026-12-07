import { Hono } from 'hono';
import { logger } from 'hono/logger';
import Anthropic from '@anthropic-ai/sdk';
import { appendFile, mkdir } from 'node:fs/promises';
import { join } from 'node:path';

const app = new Hono();
app.use('*', logger());

// Middleware Keamanan: Validasi x-api-key
const APP_API_KEY = process.env.API_KEY;
if (APP_API_KEY) {
  console.log('API Key security is ENABLED');
  app.use('/extract-*', async (c, next) => {
    const requestKey = c.req.header('x-api-key');
    if (requestKey !== APP_API_KEY) {
      return c.json({ success: false, error: 'Unauthorized: Invalid or missing API Key' }, 401);
    }
    await next();
  });
} else {
  console.warn('WARNING: API Key security is DISABLED. Set API_KEY in .env to enable.');
}

// Pastikan folder logs ada
const LOG_DIR = join(process.cwd(), 'logs');
const LOG_FILE = join(LOG_DIR, 'requests.log');

async function logRequest(type: string, filename: string, model: string, found: boolean, result: string | null) {
  try {
    await mkdir(LOG_DIR, { recursive: true });
    const timestamp = new Date().toISOString();
    const logEntry = `[${timestamp}] Type: ${type} | Model: ${model} | File: ${filename} | Found: ${found} | Result: ${result || 'N/A'}\n`;
    await appendFile(LOG_FILE, logEntry);
  } catch (err) {
    console.error('Failed to write log:', err);
  }
}

// Inisialisasi Claude (membaca ANTHROPIC_API_KEY dari environment)
if (!process.env.ANTHROPIC_API_KEY) {
  console.error('CRITICAL: ANTHROPIC_API_KEY is not set in environment variables');
}
const client = new Anthropic();
const modelName = process.env.CLAUDE_MODEL || "claude-haiku-5-5";
console.log(`Using model: ${modelName}`);

type ImageMediaType = 'image/jpeg' | 'image/png' | 'image/webp';

// Kirim gambar + prompt ke Claude dan kembalikan teks jawabannya
async function readTextFromImage(prompt: string, image: File): Promise<string> {
  const arrayBuffer = await image.arrayBuffer();
  const base64Image = Buffer.from(arrayBuffer).toString('base64');

  const response = await client.messages.create({
    model: modelName,
    max_tokens: 256,
    output_config: { effort: 'low' },
    messages: [
      {
        role: 'user',
        content: [
          {
            type: 'image',
            source: {
              type: 'base64',
              media_type: image.type as ImageMediaType,
              data: base64Image,
            },
          },
          { type: 'text', text: prompt },
        ],
      },
    ],
  });

  return response.content
    .filter((block) => block.type === 'text')
    .map((block) => block.text)
    .join('')
    .trim();
}

app.get('/', (c) => {
  return c.text('SerialLens API is running! 🔍');
});

app.post('/extract-serial', async (c) => {
  const body = await c.req.parseBody();
  const image = body['image'];

  if (!(image instanceof File)) {
    return c.json({ error: 'Please upload an image file under the field "image"' }, 400);
  }

  // Validasi tipe file
  const allowedTypes = ['image/jpeg', 'image/png', 'image/webp'];
  if (!allowedTypes.includes(image.type)) {
    return c.json({
      success: false,
      error: `Invalid file type: ${image.type}. Only JPEG, PNG, and WebP are allowed.`
    }, 400);
  }

  try {
    const prompt = "Act as an OCR specialist. Find and return ONLY the serial number from this image. " +
                   "Look for labels like S/N, Serial No, or sequences of characters that look like a serial number. " +
                   "IMPORTANT: If no serial number is found, return exactly 'NOT_FOUND'. " +
                   "Return ONLY the serial number or 'NOT_FOUND', no explanations, no labels, no extra text.";

    const rawResult = await readTextFromImage(prompt, image);
    const serialNumber = rawResult === 'NOT_FOUND' ? null : rawResult;
    const isFound = serialNumber !== null;

    // Simpan log secara asinkron
    logRequest('SERIAL', image.name, modelName, isFound, serialNumber);

    return c.json({
      success: true,
      found: isFound,
      serial_number: serialNumber
    });
  } catch (error: any) {
    console.error('Error extracting serial:', error);
    return c.json({
      success: false,
      error: error.message || 'Failed to process image'
    }, 500);
  }
});

app.post('/extract-mac', async (c) => {
  const body = await c.req.parseBody();
  const image = body['image'];

  if (!(image instanceof File)) {
    return c.json({ error: 'Please upload an image file under the field "image"' }, 400);
  }

  const allowedTypes = ['image/jpeg', 'image/png', 'image/webp'];
  if (!allowedTypes.includes(image.type)) {
    return c.json({
      success: false,
      error: `Invalid file type: ${image.type}. Only JPEG, PNG, and WebP are allowed.`
    }, 400);
  }

  try {
    const prompt = "Act as an OCR specialist. Find and return ONLY the MAC Address from this image. " +
                   "MAC addresses are typically 12-digit hexadecimal characters, often separated by colons (:) or hyphens (-). " +
                   "IMPORTANT: If no MAC Address is found, return exactly 'NOT_FOUND'. " +
                   "Return ONLY the MAC Address or 'NOT_FOUND', no explanations, no labels, no extra text.";

    const rawResult = await readTextFromImage(prompt, image);
    const macAddress = rawResult === 'NOT_FOUND' ? null : rawResult;
    const isFound = macAddress !== null;

    // Simpan log secara asinkron
    logRequest('MAC', image.name, modelName, isFound, macAddress);

    return c.json({
      success: true,
      found: isFound,
      mac_address: macAddress
    });
  } catch (error: any) {
    console.error('Error extracting MAC:', error);
    return c.json({
      success: false,
      error: error.message || 'Failed to process image'
    }, 500);
  }
});

const port = process.env.PORT || 3000;
console.log(`\n🚀 SerialLens is starting...`);
console.log(`📍 Port: ${port}`);
console.log(`🧠 Model: ${modelName}`);

Bun.serve({
  port,
  fetch: app.fetch,
});
