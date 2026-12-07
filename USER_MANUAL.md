# TaskFlow user manual

Use the [README](README.md) to start the API and frontend and seed the development accounts. Open [TaskFlow](http://localhost:3000).

## Sign in and verify

1. Enter your email address and password and choose **Continue**.
2. Enter the six-digit code in **Verification code**. In local development, **Get development code** fills the field from the API’s development mailbox.
3. Choose **Verify and sign in**. If the code expires after five minutes or you reach five failed attempts, choose **Back to sign in** and request a new code.

Choose **Sign out** in the header to end your browser session. Reloading the page also clears the session.

## Admin

1. Sign in with `admin@example.com` and `Admin@123`.
2. Enter a title, optional description, and priority in **Create a task**. Choose **Create task**.
3. Select tasks in **All tasks**, choose **James Bond** in **Assign to**, and choose **Assign selected**.
4. Check the confirmation and the assignee shown on each row. **Refresh** fetches the current API list.

To reassign a task, select it, choose a different available staff member, and submit the assignment again. The default seed provides one staff user.

## Staff

1. Sign in with `jamesbond@example.com` and `James@123`.
2. Check **My assigned tasks**. An uncached read shows **Cache MISS**. Choose **Refresh** within 30 seconds to see **Cache HIT**. A fresh assignment affecting your list causes the next read to miss.
3. Choose **Attempt to create a task**. TaskFlow sends a real request and displays the API’s **403 Forbidden** response.

## Exercise the API with Swagger UI

1. Open [Swagger UI](http://127.0.0.1:8080/swagger-ui/) and expand **POST /seed/users**. Choose **Try it out**, then **Execute**.
2. Execute **POST /auth/login** with the desired account and copy `login_challenge_id`.
3. Execute **GET /dev/email-logs/latest** with that ID as `challenge_id`. Copy the code, including any leading zero.
4. Execute **POST /auth/verify-2fa** with the challenge ID and code as a JSON string. Copy `access_token`.
5. Choose **Authorize**, paste the token, and apply it. Swagger adds the bearer prefix. Use the Admin token to create, list, or assign tasks. To test staff permissions, repeat the login and replace the token.
