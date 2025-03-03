from fastapi import FastAPI
from pydantic import BaseModel
from typing import Optional, Dict, Any

app = FastAPI(title="Basic API Server")

class DataPayload(BaseModel):
    data: Dict[str, Any]

@app.get("/")
def home():
    return {"message": "PlannerITI API"}


@app.head("/api/keepalive")
def keepalive():
    return {"status": "alive"}

if __name__ == "__main__":
    import uvicorn
    uvicorn.run(app, host="0.0.0.0", port=5000)
