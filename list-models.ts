import Anthropic from '@anthropic-ai/sdk';

if (!process.env.ANTHROPIC_API_KEY) {
  console.error('Error: ANTHROPIC_API_KEY is not set in environment variables');
  process.exit(1);
}

const client = new Anthropic();

async function listModels() {
  try {
    console.log('Available Models:');
    for await (const m of client.models.list()) {
      console.log(`- ${m.id} (${m.display_name})`);
    }
  } catch (error) {
    console.error('Failed to list models:', error);
  }
}

listModels();
