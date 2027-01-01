-- How the website is read. Each query runs on its own in Cloudflare's Analytics Engine SQL API, which keeps three months.
-- worker.mjs writes the rows: index1 the page view, blob1 the page, blob2 the kind of row (page, part or click),
-- blob3 the part where the visitor left, the part or the click, blob4 phone or computer, double1 seconds, double2 depth in %.
-- A page hidden several times sends its count again, so each view is first brought back to one row.

-- Pages: views, the middle time, and how many reached the end
SELECT page, device, count() AS views, quantileExactWeighted(0.5)(seconds, 1) AS median_seconds, quantileExactWeighted(0.5)(depth, 1) AS median_depth, countIf(depth >= 95) AS to_the_end
FROM (SELECT index1, blob1 AS page, blob4 AS device, max(double1) AS seconds, max(double2) AS depth FROM assieme_visits WHERE blob2 = 'page' AND timestamp > NOW() - INTERVAL '30' DAY GROUP BY index1, page, device)
GROUP BY page, device ORDER BY views DESC;

-- The start page, part by part: who reached it, and the middle time there
SELECT part, device, count() AS reached, quantileExactWeighted(0.5)(seconds, 1) AS median_seconds
FROM (SELECT index1, blob3 AS part, blob4 AS device, max(double1) AS seconds FROM assieme_visits WHERE blob1 = '/' AND blob2 = 'part' AND timestamp > NOW() - INTERVAL '30' DAY GROUP BY index1, part, device)
GROUP BY part, device ORDER BY reached DESC;

-- Where visitors left the start page
SELECT part, device, count() AS left_here
FROM (SELECT index1, blob4 AS device, argMax(blob3, double1) AS part FROM assieme_visits WHERE blob1 = '/' AND blob2 = 'page' AND timestamp > NOW() - INTERVAL '30' DAY GROUP BY index1, device)
GROUP BY part, device ORDER BY left_here DESC;

-- Clicks: page views with at least one
SELECT blob1 AS page, blob3 AS click, blob4 AS device, count(DISTINCT index1) AS views
FROM assieme_visits WHERE blob2 = 'click' AND timestamp > NOW() - INTERVAL '30' DAY
GROUP BY page, click, device ORDER BY views DESC;
