import os
from sendgrid import SendGridAPIClient
from sendgrid.helpers.mail import Mail
from dotenv import load_dotenv

load_dotenv()

def send_email(to_email: str, subject: str, html_content: str):
    """Send an email using SendGrid."""
    try:
        message = Mail(
            from_email=os.environ.get('FROM_EMAIL'),
            to_emails=to_email,
            subject=subject,
            html_content=html_content
        )
        
        sg = SendGridAPIClient(os.environ.get('SENDGRID_API_KEY'))
        response = sg.send(message)
        return {
            "status_code": response.status_code,
            "success": 200 <= response.status_code < 300
        }
    except Exception as e:
        return {
            "status_code": 500,
            "success": False,
            "error": str(e)
        }

def send_verification_email(to_email: str, verification_url: str):
    """Send a verification email to a new user."""
    subject = "Verify your PlannerITI account"
    html_content = f"""
    <h2>Welcome to PlannerITI!</h2>
    <p>Please click the link below to verify your email address:</p>
    <p><a href="{verification_url}">Verify Email Address</a></p>
    <p>If you didn't create a PlannerITI account, you can safely ignore this email.</p>
    """
    return send_email(to_email, subject, html_content)