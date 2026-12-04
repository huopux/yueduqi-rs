//! 阅读器 Web 端：axum 后端 + 复用单页前端。
//!
//! 本机：  cargo run -p yueduqi-web          → http://127.0.0.1:8000
//! 局域网：cargo run -p yueduqi-web -- --lan → 打印手机可访问的地址

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde::Serialize;
use yueduqi_core::{db, parser, repo, Connection};

/// sqlite 连接串行化（axum 多线程处理请求）。
type Db = Arc<Mutex<Connection>>;

const INDEX_HTML: &str = include_str!("../assets/index.html");

// ---------- DTO ----------

#[derive(Serialize)]
struct BookJson {
    id: i64,
    title: String,
    author: String,
    file_path: String,
    added_at: String,
    chapter_count: i64,
    percent: i64,
}

#[derive(Serialize)]
struct ChapterMetaJson {
    seq: i64,
    title: String,
}

#[derive(Serialize)]
struct ChapterJson {
    seq: i64,
    title: String,
    content: String,
}

#[derive(Serialize)]
struct ProgressJson {
    chapter_seq: i64,
    scroll_pos: i64,
    updated_at: String,
}

#[derive(serde::Deserialize)]
struct ProgressIn {
    chapter_seq: i64,
    #[serde(default)]
    scroll_pos: i64,
}

#[derive(Serialize)]
struct ImportResult {
    id: i64,
    title: String,
    chapter_count: usize,
}

type ApiResult<T> = std::result::Result<T, (StatusCode, String)>;

fn err(status: StatusCode, msg: impl Into<String>) -> (StatusCode, String) {
    (status, msg.into())
}

// ---------- 处理器 ----------

async fn list_books(State(db): State<Db>) -> ApiResult<Json<Vec<BookJson>>> {
    let conn = db.lock().unwrap();
    let books = repo::list_books(&conn).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(
        books
            .into_iter()
            .map(|b| {
                let percent = b.percent().unwrap_or(0);
                BookJson {
                    id: b.book.id,
                    title: b.book.title,
                    author: b.book.author,
                    file_path: b.book.file_path,
                    added_at: b.book.added_at,
                    chapter_count: b.chapter_count,
                    percent,
                }
            })
            .collect(),
    ))
}

/// multipart 文件名按 latin-1 解码出的 UTF-8 乱码还原（浏览器上传常见）。
fn fix_filename(name: &str) -> String {
    if name.chars().all(|c| (c as u32) <= 0xFF) {
        let bytes: Vec<u8> = name.chars().map(|c| c as u8).collect();
        if let Ok(s) = String::from_utf8(bytes) {
            return s;
        }
    }
    name.to_string()
}

async fn import_book(State(db): State<Db>, mut multipart: Multipart) -> ApiResult<(StatusCode, Json<ImportResult>)> {
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() != Some("file") {
            continue;
        }
        let filename = fix_filename(field.file_name().unwrap_or("未命名.txt"));
        let raw = field
            .bytes()
            .await
            .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        if raw.is_empty() {
            return Err(err(StatusCode::BAD_REQUEST, "文件为空"));
        }
        let (title, chapters) = parser::parse_bytes(&filename, &raw)
            .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        let chapter_count = chapters.len();
        let mut conn = db.lock().unwrap();
        let book_id = repo::add_book(&conn, &title, "", &filename)
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        repo::add_chapters(&mut conn, book_id, &chapters)
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        return Ok((StatusCode::CREATED, Json(ImportResult { id: book_id, title, chapter_count })));
    }
    Err(err(StatusCode::BAD_REQUEST, "请求中没有文件"))
}

async fn delete_book(State(db): State<Db>, Path(book_id): Path<i64>) -> ApiResult<StatusCode> {
    let conn = db.lock().unwrap();
    if repo::get_book(&conn, book_id).ok().flatten().is_none() {
        return Err(err(StatusCode::NOT_FOUND, "书不存在"));
    }
    repo::delete_book(&conn, book_id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::OK)
}

async fn list_chapters(State(db): State<Db>, Path(book_id): Path<i64>) -> ApiResult<Json<Vec<ChapterMetaJson>>> {
    let conn = db.lock().unwrap();
    if repo::get_book(&conn, book_id).ok().flatten().is_none() {
        return Err(err(StatusCode::NOT_FOUND, "书不存在"));
    }
    let toc = repo::list_chapters(&conn, book_id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(toc.into_iter().map(|c| ChapterMetaJson { seq: c.seq, title: c.title }).collect()))
}

async fn get_chapter(State(db): State<Db>, Path((book_id, seq)): Path<(i64, i64)>) -> ApiResult<Json<ChapterJson>> {
    let conn = db.lock().unwrap();
    match repo::get_chapter(&conn, book_id, seq) {
        Ok(Some(c)) => Ok(Json(ChapterJson { seq: c.seq, title: c.title, content: c.content })),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "章节不存在")),
        Err(e) => Err(err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn get_progress(State(db): State<Db>, Path(book_id): Path<i64>) -> ApiResult<Json<ProgressJson>> {
    let conn = db.lock().unwrap();
    if repo::get_book(&conn, book_id).ok().flatten().is_none() {
        return Err(err(StatusCode::NOT_FOUND, "书不存在"));
    }
    match repo::get_progress(&conn, book_id) {
        Ok(Some(p)) => Ok(Json(ProgressJson {
            chapter_seq: p.chapter_seq,
            scroll_pos: p.scroll_pos,
            updated_at: p.updated_at,
        })),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "还没有阅读进度")),
        Err(e) => Err(err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn save_progress(
    State(db): State<Db>,
    Path(book_id): Path<i64>,
    Json(body): Json<ProgressIn>,
) -> ApiResult<StatusCode> {
    let conn = db.lock().unwrap();
    if repo::get_book(&conn, book_id).ok().flatten().is_none() {
        return Err(err(StatusCode::NOT_FOUND, "书不存在"));
    }
    repo::save_progress(&conn, book_id, body.chapter_seq, body.scroll_pos)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(StatusCode::OK)
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

pub fn create_app(conn: Connection) -> Router {
    let db: Db = Arc::new(Mutex::new(conn));
    Router::new()
        .route("/", get(index))
        .route("/api/books", get(list_books).post(import_book))
        .route("/api/books/{id}", delete(delete_book))
        .route("/api/books/{id}/chapters", get(list_chapters))
        .route("/api/books/{id}/chapters/{seq}", get(get_chapter))
        .route("/api/books/{id}/progress", get(get_progress).put(save_progress))
        .layer(DefaultBodyLimit::max(512 * 1024 * 1024)) // 大部头小说也能传
        .with_state(db)
}

fn lan_ip() -> String {
    // 向公共地址发一个「不真正发包」的 UDP 连接，看出口网卡的局域网 IP
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("8.8.8.8:80")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let lan = args.iter().any(|a| a == "--lan");
    let port: u16 = args
        .windows(2)
        .find(|w| w[0] == "--port")
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(8000);

    let conn = db::connect(None).expect("数据库打开失败");
    let app = create_app(conn);

    let host = if lan { "0.0.0.0" } else { "127.0.0.1" };
    if lan {
        println!("局域网模式已开启，手机浏览器访问：http://{}:{}", lan_ip(), port);
        println!("（若打不开，请在 Windows 防火墙中放行该端口）");
    } else {
        println!("本机模式：http://127.0.0.1:{port}");
    }

    let addr: SocketAddr = format!("{host}:{port}").parse().unwrap();
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use std::path::Path as FsPath;
    use tower::ServiceExt;

    fn app() -> Router {
        let conn = db::connect(Some(FsPath::new(":memory:"))).unwrap();
        create_app(conn)
    }

    async fn body_string(res: axum::response::Response) -> String {
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn multipart_body(filename: &str, content: &[u8]) -> (String, Vec<u8>) {
        let boundary = "TESTBOUNDARY";
        let mut body = Vec::new();
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: text/plain\r\n\r\n").as_bytes());
        body.extend_from_slice(content);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        (format!("multipart/form-data; boundary={boundary}"), body)
    }

    async fn import_sample(app: &Router) -> i64 {
        let (ct, body) = multipart_body("测试小说.txt", "第一章 起\n内容一\n第二章 承\n内容二".as_bytes());
        let res = app
            .clone()
            .oneshot(Request::post("/api/books").header("content-type", ct).body(Body::from(body)).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let json: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
        json["id"].as_i64().unwrap()
    }

    #[tokio::test]
    async fn index_served() {
        let res = app().oneshot(Request::get("/").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(body_string(res).await.contains("阅读器"));
    }

    #[tokio::test]
    async fn import_list_toc_chapter() {
        let app = app();
        let bid = import_sample(&app).await;

        let res = app.clone().oneshot(Request::get("/api/books").body(Body::empty()).unwrap()).await.unwrap();
        let books: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
        assert_eq!(books[0]["title"], "测试小说");
        assert_eq!(books[0]["chapter_count"], 2);

        let res = app.clone().oneshot(Request::get(&format!("/api/books/{bid}/chapters")).body(Body::empty()).unwrap()).await.unwrap();
        let toc: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
        assert_eq!(toc[0]["title"], "第一章 起");

        let res = app.clone().oneshot(Request::get(&format!("/api/books/{bid}/chapters/1")).body(Body::empty()).unwrap()).await.unwrap();
        let ch: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
        assert_eq!(ch["content"], "内容二");
    }

    #[tokio::test]
    async fn progress_404_then_save_and_read() {
        let app = app();
        let bid = import_sample(&app).await;

        let res = app.clone().oneshot(Request::get(&format!("/api/books/{bid}/progress")).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);

        let res = app.clone().oneshot(
            Request::put(&format!("/api/books/{bid}/progress"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"chapter_seq": 1, "scroll_pos": 300}"#))
                .unwrap(),
        ).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app.clone().oneshot(Request::get(&format!("/api/books/{bid}/progress")).body(Body::empty()).unwrap()).await.unwrap();
        let p: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
        assert_eq!(p["chapter_seq"], 1);
        assert_eq!(p["scroll_pos"], 300);

        // 书架空进度应反映百分比（2 章读到第 2 章 = 100）
        let res = app.clone().oneshot(Request::get("/api/books").body(Body::empty()).unwrap()).await.unwrap();
        let books: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
        assert_eq!(books[0]["percent"], 100);
    }

    #[tokio::test]
    async fn delete_book_flow() {
        let app = app();
        let bid = import_sample(&app).await;
        let res = app.clone().oneshot(Request::delete(&format!("/api/books/{bid}")).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let res = app.clone().oneshot(Request::get(&format!("/api/books/{bid}/chapters")).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn import_empty_file_rejected() {
        let (ct, body) = multipart_body("空.txt", b"");
        let res = app().oneshot(Request::post("/api/books").header("content-type", ct).body(Body::from(body)).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn missing_book_404() {
        let res = app().oneshot(Request::get("/api/books/999/chapters").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn fix_filename_restores_utf8_mojibake() {
        // 「示例小说.txt」的 UTF-8 字节被按 latin-1 解码后的样子
        let mojibake: String = "示例小说.txt".as_bytes().iter().map(|&b| b as char).collect();
        assert_eq!(fix_filename(&mojibake), "示例小说.txt");
        // 正常 ASCII 名不受影响
        assert_eq!(fix_filename("book.txt"), "book.txt");
    }
}
