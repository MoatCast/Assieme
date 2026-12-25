// The picture a shared link shows, on every page. It is public/share.png: the opening with the headline.
/** @param {string} root the address of the start page, with a slash at its end */
export const share = (root) => ({
  'og:image': `${root}share.png`,
  'og:image:width': '1200',
  'og:image:height': '630',
  'og:image:alt': 'Coding agents you don’t have to watch. A pixel-art band plays on a stage. One player raises a hand, and a label says: planner needs you.',
});
