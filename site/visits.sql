-- How the website is read. Each query runs on its own in Cloudflare's Analytics Engine SQL API, which keeps three months.
-- worker.mjs writes one row each time a page is hidden, with the whole count so far, so each view is first brought back to
-- one row. blob1 the page, blob2 phone or computer, blob3 the part where the visitor left, blob4 the view, double1 seconds,
-- double2 depth in %, double3 to double13 the seconds on each part (-1: not reached), double14 to double18 the clicks (0 or 1).
-- "see" takes the place of "try" on a phone. Seconds and percentages are the middle value of all views.

-- Pages
SELECT page, device, count() AS views, quantileExactWeighted(0.5)(seconds, 1) AS seconds_, quantileExactWeighted(0.5)(depth, 1) AS depth_, countIf(depth >= 95) AS to_the_end
FROM (SELECT blob4, blob1 AS page, blob2 AS device, max(double1) AS seconds, max(double2) AS depth FROM assieme_reading WHERE timestamp > NOW() - INTERVAL '30' DAY GROUP BY blob4, page, device)
GROUP BY page, device ORDER BY views DESC;

-- The start page, part by part: how many views reached it, and the seconds there
SELECT device, count() AS views,
  countIf(opening_ >= 0) AS opening_reached, quantileExactWeighted(0.5)(opening_, if(opening_ >= 0, 1, 0)) AS opening_seconds,
  countIf(try_ >= 0) AS try_reached, quantileExactWeighted(0.5)(try_, if(try_ >= 0, 1, 0)) AS try_seconds,
  countIf(see_ >= 0) AS see_reached, quantileExactWeighted(0.5)(see_, if(see_ >= 0, 1, 0)) AS see_seconds,
  countIf(demo_ >= 0) AS demo_reached, quantileExactWeighted(0.5)(demo_, if(demo_ >= 0, 1, 0)) AS demo_seconds,
  countIf(task_ >= 0) AS task_reached, quantileExactWeighted(0.5)(task_, if(task_ >= 0, 1, 0)) AS task_seconds,
  countIf(watch_ >= 0) AS watch_reached, quantileExactWeighted(0.5)(watch_, if(watch_ >= 0, 1, 0)) AS watch_seconds,
  countIf(check_ >= 0) AS check_reached, quantileExactWeighted(0.5)(check_, if(check_ >= 0, 1, 0)) AS check_seconds,
  countIf(also_ >= 0) AS also_reached, quantileExactWeighted(0.5)(also_, if(also_ >= 0, 1, 0)) AS also_seconds,
  countIf(rust_ >= 0) AS rust_reached, quantileExactWeighted(0.5)(rust_, if(rust_ >= 0, 1, 0)) AS rust_seconds,
  countIf(questions_ >= 0) AS questions_reached, quantileExactWeighted(0.5)(questions_, if(questions_ >= 0, 1, 0)) AS questions_seconds,
  countIf(ending_ >= 0) AS ending_reached, quantileExactWeighted(0.5)(ending_, if(ending_ >= 0, 1, 0)) AS ending_seconds
FROM (SELECT blob4, blob2 AS device, max(double3) AS opening_, max(double4) AS try_, max(double5) AS see_, max(double6) AS demo_, max(double7) AS task_, max(double8) AS watch_, max(double9) AS check_, max(double10) AS also_, max(double11) AS rust_, max(double12) AS questions_, max(double13) AS ending_ FROM assieme_reading WHERE timestamp > NOW() - INTERVAL '30' DAY AND blob1 = '/' GROUP BY blob4, device)
GROUP BY device;

-- Where visitors left the start page
SELECT part, device, count() AS left_here
FROM (SELECT blob4, blob2 AS device, argMax(blob3, double1) AS part FROM assieme_reading WHERE timestamp > NOW() - INTERVAL '30' DAY AND blob1 = '/' GROUP BY blob4, device)
GROUP BY part, device ORDER BY left_here DESC;

-- Clicks: views with at least one
SELECT page, device, count() AS views, sum(download_) AS download_clicks, sum(homebrew_) AS homebrew_clicks, sum(send_) AS send_clicks, sum(demo_) AS demo_clicks, sum(clip_) AS clip_clicks
FROM (SELECT blob4, blob1 AS page, blob2 AS device, max(double14) AS download_, max(double15) AS homebrew_, max(double16) AS send_, max(double17) AS demo_, max(double18) AS clip_ FROM assieme_reading WHERE timestamp > NOW() - INTERVAL '30' DAY GROUP BY blob4, page, device)
GROUP BY page, device ORDER BY views DESC;
