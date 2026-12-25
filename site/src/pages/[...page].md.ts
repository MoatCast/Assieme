import type { APIRoute } from 'astro';
import { plain, plainPages } from '../data/plain';

export const getStaticPaths = () => plainPages.map((id) => ({ params: { page: `${id}/index`.replace(/^\//, '') }, props: { id } }));
export const GET: APIRoute = async ({ props, site }) => new Response(await plain(props.id, site!));
