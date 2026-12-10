use opossum_core::types::api_types::ErrorResponse;
use reqwest::{Client, Response, header::ACCEPT};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;

#[derive(Clone)]
pub struct HTTPClient {
    client: Client,
    base_url: String,
}

impl Default for HTTPClient {
    fn default() -> Self {
        Self {
            client: Client::new(),
            base_url: "http://localhost:8001".to_string(),
        }
    }
}

impl HTTPClient {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub const fn client(&self) -> &Client {
        &self.client
    }
    #[must_use]
    pub fn url(&self, route: &str) -> String {
        format!("{}{}", self.base_url, route)
    }
    /// The root every route hangs off, e.g. `http://localhost:8001`.
    ///
    /// Handed out for the cases where a URL is not fetched here but by something else - the webview
    /// loading 3D geometry, say - so that the address of the backend stays stated in one place.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }
    /// Send a POST reqeust to the given route with the provided body.
    ///
    /// # Errors
    ///
    /// This function will return an error if the request fails or if the response cannot be deserialized into the expected type.
    pub async fn post<B: Serialize + DeserializeOwned + Clone, R: Serialize + DeserializeOwned>(
        &self,
        route: &str,
        body: B,
    ) -> Result<R, String> {
        let res = self.client().post(self.url(route)).json(&body).send().await;
        if let Ok(response) = res {
            self.process_response::<R>(response).await
        } else {
            Err(format!("Error on post request on route: \"{route}\""))
        }
    }

    /// Send a POST request to the given route with a RON body.
    ///
    /// # Errors
    ///
    /// This function will return an error if serialization to RON fails,
    /// the request fails, or the response processing fails.
    pub async fn post_ron<B: Serialize, R: Serialize + DeserializeOwned>(
        &self,
        route: &str,
        body: B,
    ) -> Result<R, String> {
        let serialized = ron::to_string(&body)
            .map_err(|e| format!("Failed to serialize body using RON: {e}"))?;
        let res = self
            .client()
            .post(self.url(route))
            .header(reqwest::header::CONTENT_TYPE, "application/ron")
            .body(serialized)
            .send()
            .await;
        if let Ok(response) = res {
            self.process_response::<R>(response).await
        } else {
            Err(format!("Error on post request on route: \"{route}\""))
        }
    }

    /// Send a POST request to the given route with no body.
    ///
    /// # Errors
    ///
    /// This function will return an error if the request fails or if the response cannot be
    /// deserialized into the expected type.
    pub async fn post_no_body<R: Serialize + DeserializeOwned>(
        &self,
        route: &str,
    ) -> Result<R, String> {
        let res = self.client().post(self.url(route)).send().await;
        if let Ok(response) = res {
            self.process_response::<R>(response).await
        } else {
            Err(format!("Error on post request on route: \"{route}\""))
        }
    }
    /// Send a PUT request with a raw string body, but expect a JSON response.
    ///
    /// # Errors
    ///
    /// This function will return an error if the request fails or if the response cannot be deserialized into the expected type.
    pub async fn put_string_receive_json<R: Serialize + DeserializeOwned>(
        &self,
        route: &str,
        body: String,
    ) -> Result<R, String> {
        // Use .body() to send the raw string exactly as it is, NOT .json()
        let res = self.client().put(self.url(route)).body(body).send().await;
        if let Ok(response) = res {
            self.process_response::<R>(response).await
        } else {
            Err(format!("Error on put request on route: \"{route}\""))
        }
    }
    /// Send a PATCH request with a JSON body and deserialize the JSON response.
    pub async fn patch_receive_json<B: Serialize, R: Serialize + DeserializeOwned>(
        &self,
        route: &str,
        body: B,
    ) -> Result<R, String> {
        let res = self
            .client()
            .patch(self.url(route))
            .json(&body)
            .send()
            .await
            .map_err(|_| format!("Error on patch request on route: \"{route}\""))?;
        self.process_response::<R>(res).await
    }

    /// Send a PUT request with a JSON body and deserialize the JSON response.
    pub async fn put_receive_json<B: Serialize, R: Serialize + DeserializeOwned>(
        &self,
        route: &str,
        body: B,
    ) -> Result<R, String> {
        let res = self
            .client()
            .put(self.url(route))
            .json(&body)
            .send()
            .await
            .map_err(|_| format!("Error on put request on route: \"{route}\""))?;
        self.process_response::<R>(res).await
    }

    /// Send a PATCH request with a RON body and deserialize the JSON response.
    pub async fn patch_ron_receive_json<B: Serialize, R: Serialize + DeserializeOwned>(
        &self,
        route: &str,
        body: B,
    ) -> Result<R, String> {
        let serialized = ron::ser::to_string(&body)
            .map_err(|_| "Error serializing body using ron".to_string())?;
        let res = self
            .client()
            .patch(self.url(route))
            .header("Content-Type", "application/ron")
            .body(serialized)
            .send()
            .await
            .map_err(|_| format!("Error on patch request on route: \"{route}\""))?;
        self.process_response::<R>(res).await
    }

    /// Send a DELETE request to the given route with the provided body.
    ///
    /// # Errors
    ///
    /// This function will return an error if
    ///
    /// - the request fails (e.g. the route is not reachable)
    /// - the response cannot be deserialized into the expected type
    pub async fn delete<R: Serialize + DeserializeOwned>(&self, route: &str) -> Result<R, String> {
        let res = self.client().delete(self.url(route)).send().await;
        if let Ok(response) = res {
            self.process_response::<R>(response).await
        } else {
            Err(format!("Error on delete request from route: \"{route}\""))
        }
    }

    /// Send a GET request to the given route.
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the request fails (e.g. the route is not reachable)
    /// - the response cannot be deserialized into the expected type
    pub async fn get<R: Serialize + DeserializeOwned>(&self, route: &str) -> Result<R, String> {
        let res = self.client().get(self.url(route)).send().await;
        if let Ok(response) = res {
            self.process_response::<R>(response).await
        } else {
            Err(format!("Error on get request from route: \"{route}\""))
        }
    }
    /// Send a GET request to the given route and expect a pure `string`.
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the request fails (e.g. the route is not reachable)
    /// - the response cannot be deserialized into a `string`
    pub async fn get_raw(&self, route: &str) -> Result<String, String> {
        let res = self.client().get(self.url(route)).send().await;
        if let Ok(response) = res {
            self.process_response_raw(response).await
        } else {
            Err(format!("Error on get request from route: \"{route}\""))
        }
    }

    /// Send a GET request to the given route accepting RON data
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the request fails (e.g. the route is not reachable)
    /// - the response cannot be deserialized into the expected type
    pub async fn get_ron<R: Serialize + DeserializeOwned>(&self, route: &str) -> Result<R, String> {
        let res = self
            .client()
            .get(self.url(route))
            .header(ACCEPT, "application/ron")
            .send()
            .await;
        if let Ok(response) = res {
            self.process_response_ron::<R>(response).await
        } else {
            Err(format!("Error on get request from route: \"{route}\""))
        }
    }
    /// Helper method to format an error response.
    ///
    /// It first tries to deserialize the body into an `ErrorResponse`.
    /// If that fails (e.g. plain text 413, HTML error page), it falls back
    /// to formatting the HTTP status code and raw response body.
    async fn handle_error_response(res: Response) -> String {
        let status = res.status();
        let reason = status.canonical_reason().unwrap_or("Unknown Status");

        // Read the body as plain text first so we do not lose it on deserialization failure
        let body_text = res
            .text()
            .await
            .unwrap_or_else(|_| "<failed to read response body>".to_string());

        // Attempt to parse the structured OPOSSUM ErrorResponse JSON
        if let Ok(err_res) = serde_json::from_str::<ErrorResponse>(&body_text) {
            format!(
                "Error {}: {} - {}",
                err_res.status, err_res.category, err_res.message
            )
        } else {
            let trimmed_body = body_text.trim();
            if trimmed_body.is_empty() {
                format!("HTTP request failed with status {status} ({reason})")
            } else {
                format!("HTTP request failed with status {status} ({reason}): {trimmed_body}")
            }
        }
    }
    /// Process the response from the server.
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the response cannot be deserialized into the expected type
    /// - the server returned a non-success HTTP status code
    pub async fn process_response<R: Serialize + DeserializeOwned>(
        &self,
        res: Response,
    ) -> Result<R, String> {
        if res.status().is_success() {
            let is_ron = res
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|s| s.contains("application/ron"));
            if is_ron {
                let text = res.text().await.map_err(|e| e.to_string())?;
                ron::from_str::<R>(&text).map_err(|e| format!("Failed to parse RON response: {e}"))
            } else {
                let text = res.text().await.map_err(|e| e.to_string())?;
                if text.trim().is_empty() {
                    let json_val = json!("");
                    serde_json::from_value(json_val).map_err(|e| {
                        format!(
                            "Failed to deserialize default string when no content returned: {e}"
                        )
                    })
                } else {
                    serde_json::from_str::<R>(&text).map_err(|e| {
                        format!("Failed to deserialize response body into requested struct: {e}")
                    })
                }
            }
        } else {
            Err(Self::handle_error_response(res).await)
        }
    }
    /// Process the response of an API call expecting raw text.
    ///
    /// # Errors
    ///
    /// This function will return an error if the request was not successful
    /// or if reading the response body fails.
    pub async fn process_response_raw(&self, res: Response) -> Result<String, String> {
        if res.status().is_success() {
            res.text().await.map_err(|e| e.to_string())
        } else {
            Err(Self::handle_error_response(res).await)
        }
    }
    /// Process the response from the server assuming RON format.
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the server returned a non-success HTTP status code
    /// - the response cannot be deserialized from RON into the expected type
    pub async fn process_response_ron<R: Serialize + DeserializeOwned>(
        &self,
        res: Response,
    ) -> Result<R, String> {
        if res.status().is_success() {
            let text = res.text().await.map_err(|e| e.to_string())?;
            ron::from_str::<R>(&text).map_err(|e| format!("Failed to parse RON response: {e}"))
        } else {
            Err(Self::handle_error_response(res).await)
        }
    }
}
