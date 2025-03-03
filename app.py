from fastapi import FastAPI
from pydantic import BaseModel
from typing import Optional, Dict, Any

app = FastAPI(title="Basic API Server")

class DataPayload(BaseModel):
    data: Dict[str, Any]

@app.get("/")
def home():
    return {"message": "Welcome to the basic FastAPI server!"}

@app.get("/api/hello")
def hello(name: str = "World"):
    return {"message": f"Hello, {name}!"}

@app.post("/api/data")
def receive_data(payload: DataPayload):
    return {"received": payload.data, "status": "success"}

if __name__ == "__main__":
    import uvicorn
    uvicorn.run(app, host="0.0.0.0", port=5000)
