import type { APIRoute } from 'astro';
import { index } from '../../../data/install-skill';

export const GET: APIRoute = () => Response.json(index);
