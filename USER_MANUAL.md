# TaskFlow user manual

Use the [README](README.md) to start the API and frontend and seed the development accounts. Open [TaskFlow](http://localhost:3000).

## Sign in and verify

1. Enter your email address and password and choose **Continue**.
2. Enter the six-digit code in **Verification code**. In local development, **Get development code** fills the field from the API’s development mailbox.
3. Choose **Verify and sign in**. If the code expires after five minutes or you reach five failed attempts, choose **Back to sign in** and request a new code.

Choose **Sign out** in the header to end your browser session. Reloading restores the session until it expires. Choose **Retry** if the session check encounters a temporary API error.

## Admin

1. Sign in with `admin@example.com` and `Admin@123`.
2. Enter a title, optional description, and priority in **Create a task**. Choose **Create task**.
3. Use the row checkboxes or **Select all visible tasks** in **All tasks**, choose **James Bond** in **Assign to**, and choose **Assign selected**.
4. Check the confirmation and the assignee shown on each row. **Refresh** fetches the current API list.

To reassign a task, select it, choose a different available staff member, and submit the assignment again. The default seed provides one staff user.

Choose **Delete** on a row to remove one task. To remove several, select visible rows and choose **Delete selected**. Confirm the prompt before deletion. A failed request keeps the selected rows so you can retry.

### Export and import CSV

- Choose **Export selected** to download the checked visible tasks. The file includes `title,description,priority`. The exporter prefixes formula-like text with a literal apostrophe for spreadsheets. Reimport preserves that apostrophe as part of the task text. Remove it in a plain-text editor if you want the original value restored.
- Choose **Download CSV template**, replace or extend the example rows, and keep the header `title,description,priority`. Use `low`, `medium`, or `high` for priority. Save as UTF-8 CSV with up to 1 MB and 200 data records.
- Choose your file and **Import CSV**. Fix any reported rows and resubmit the entire file. Row 1 is the header, and a quoted multiline field is part of one record. A successful import adds all tasks as To do, unassigned, with the signed-in admin as creator.

## Staff

1. Sign in with `jamesbond@example.com` and `James@123`.
2. Check **My assigned tasks**. An uncached read shows **Cache MISS**. Choose **Refresh** within 30 seconds to see **Cache HIT**. A fresh assignment affecting your list causes the next read to miss.
3. Choose **Attempt to create a task**. TaskFlow sends a real request and displays the API’s **403 Forbidden** response.

## Exercise the API with Swagger UI

1. Open [Swagger UI](http://localhost:3000/swagger-ui/) and expand **POST /seed/users**. Choose **Try it out**, then **Execute**.
2. Execute **POST /auth/login** with the desired account and copy `login_challenge_id`.
3. Execute **GET /dev/email-logs/latest** with that ID as `challenge_id`. Copy the code, including any leading zero.
4. Execute **POST /auth/verify-2fa** with the challenge ID and code as a JSON string. Swagger sends the browser cookie on subsequent requests. Use **GET /auth/me** to confirm the current user and **POST /auth/logout** before switching accounts.
5. For a Bearer walkthrough from the command line, use the HTTP validation script in [Testing.md](Testing.md).
